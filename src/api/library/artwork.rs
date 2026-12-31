use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::cover_cache::sha1_hex;
use crate::domain::library::cover_compress::{
    CompressCoversInput, CompressCoversResult, CoverLibraryStatsOptions, CoverLibraryStatsResponse,
    compress_library_covers, get_cover_library_stats,
};
use crate::domain::library::repository::LibraryRepository;

/// 封面引用响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryArtworkResponse {
    /// 归属类型（song / album）。
    pub owner_kind: String,
    /// 归属 ID。
    pub owner_id: i64,
    /// 封面来源类型。
    pub source_kind: String,
    /// 封面路径（sidecar 时有值）。
    pub source_path: Option<String>,
    /// 图片 MIME（如 `image/jpeg`、`image/png`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// 原始封面字节大小。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_size: Option<i64>,
    /// 封面像素宽度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    /// 封面像素高度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
}

/// 曲库封面元数据统计查询参数。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct CoverStatsQuery {
    /// 判定为「超大封面」的最低字节门槛（默认 `1_048_576` 即 1 MiB）。
    #[serde(default)]
    pub min_bytes: Option<u64>,
    /// 可选曲库根目录 ID 过滤。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 是否自动为存量缺失体积/分辨率的 `artwork_refs` 回填元数据（默认 `true`）。
    #[serde(default)]
    pub backfill_metadata: Option<bool>,
    /// Top 超大封面返回上限（默认 20，最大 200）。
    #[serde(default)]
    pub top_limit: Option<usize>,
}

/// 歌曲封面字节查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibrarySongArtworkQuery {
    /// 尺寸：`thumb` 或 `full`（默认 full）。
    pub size: Option<String>,
}

/// 返回封面引用。
///
/// # 参数
/// - `state`：应用状态
/// - `owner_kind`：归属类型
/// - `owner_id`：归属 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryArtworkResponse>>, ApiError>`：封面引用
#[utoipa::path(
    get,
    path = "/api/library/artwork/{owner_kind}/{owner_id}",
    params(
        ("owner_kind" = String, Path, description = "归属类型：song 或 album"),
        ("owner_id" = i64, Path, description = "归属 ID")
    ),
    responses(
        (status = 200, description = "封面引用", body = crate::api::response::ApiResponse<LibraryArtworkResponse>)
    )
)]
pub async fn artwork(
    State(state): State<AppState>,
    Path((owner_kind, owner_id)): Path<(String, i64)>,
) -> Result<Json<ApiResponse<LibraryArtworkResponse>>, ApiError> {
    let owner_kind = owner_kind.trim().to_ascii_lowercase();
    if owner_kind != "song" && owner_kind != "album" {
        return Err(ApiError::invalid_request("invalid_owner_kind"));
    }

    let repo = LibraryRepository::new(state.settings.clone());
    let record = repo
        .artwork_ref(&owner_kind, owner_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found(format!("artwork_not_found:{owner_kind}:{owner_id}")))?;

    Ok(Json(ApiResponse::ok(LibraryArtworkResponse {
        owner_kind,
        owner_id,
        source_kind: record.source_kind,
        source_path: record.source_path,
        mime: record.mime,
        byte_size: record.byte_size,
        width: record.width,
        height: record.height,
    })))
}

/// 查询曲库封面格式分布、体积分档与 Top 超大封面列表（可选自动回填存量元数据）。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：筛选阈值、根目录与回填开关
///
/// # 返回值
/// - `Result<Json<ApiResponse<CoverLibraryStatsResponse>>, ApiError>`：封面统计报告
#[utoipa::path(
    get,
    path = "/api/library/covers/stats",
    operation_id = "library_covers_stats",
    params(CoverStatsQuery),
    responses(
        (status = 200, description = "曲库封面格式与体积分布统计", body = crate::api::response::ApiResponse<CoverLibraryStatsResponse>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn library_covers_stats(
    State(state): State<AppState>,
    Query(query): Query<CoverStatsQuery>,
) -> Result<Json<ApiResponse<CoverLibraryStatsResponse>>, ApiError> {
    let defaults = CoverLibraryStatsOptions::default();
    let options = CoverLibraryStatsOptions {
        min_bytes: query.min_bytes.unwrap_or(defaults.min_bytes),
        root_id: query.root_id,
        backfill_metadata: query
            .backfill_metadata
            .unwrap_or(defaults.backfill_metadata),
        top_limit: query.top_limit.unwrap_or(defaults.top_limit),
    };
    let stats = get_cover_library_stats(&state.library, &options).await?;
    Ok(Json(ApiResponse::ok(stats)))
}

/// 批量预览或原子压缩曲库超大内嵌封面（默认 `dry_run = true`，受只读保护约束）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：压缩阈值、尺寸、质量、目标格式与演练开关
///
/// # 返回值
/// - `Result<Json<ApiResponse<CompressCoversResult>>, ApiError>`：汇总统计与逐曲目明细
#[utoipa::path(
    post,
    path = "/api/library/covers/compress",
    operation_id = "library_compress_covers",
    request_body = CompressCoversInput,
    responses(
        (status = 200, description = "内嵌封面压缩预览或执行结果", body = crate::api::response::ApiResponse<CompressCoversResult>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn library_compress_covers(
    State(state): State<AppState>,
    Json(req): Json<CompressCoversInput>,
) -> Result<Json<ApiResponse<CompressCoversResult>>, ApiError> {
    let result = compress_library_covers(&state.library, &req).await?;
    Ok(Json(ApiResponse::ok(result)))
}

/// 返回歌曲封面字节（支持 full/thumb，以及简单 Range）。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
/// - `query`：尺寸参数
/// - `headers`：请求头（读取 Range）
///
/// # 返回值
/// - `Result<Response, ApiError>`：图片字节或 404
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/artwork",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    params(
        ("id" = i64, Path, description = "歌曲 ID"),
        LibrarySongArtworkQuery
    ),
    responses(
        (status = 200, description = "封面图片字节"),
        (status = 206, description = "封面图片字节（Range）"),
        (status = 416, description = "Range 无法满足"),
        (status = 404, description = "无封面")
    )
)]
pub async fn song_artwork(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Query(query): Query<LibrarySongArtworkQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let size = query
        .size
        .as_deref()
        .unwrap_or("full")
        .trim()
        .to_ascii_lowercase();
    if size != "full" && size != "thumb" {
        return Err(ApiError::invalid_request("invalid_artwork_size"));
    }

    let cover = state
        .library
        .artwork_bytes_for_song(song_id, &size)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found(format!("artwork_not_found:song:{song_id}")))?;

    let range_header = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());
    let etag_hash = cover.hash.clone().unwrap_or_else(|| sha1_hex(&cover.bytes));
    let etag = format!("\"{etag_hash}:{size}\"");
    let cache_control = "private, max-age=86400, must-revalidate";

    if range_header.is_none()
        && headers
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|inm| {
                inm.split(',')
                    .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
            })
    {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (
                    header::ETAG,
                    HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("")),
                ),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(cache_control),
                ),
            ],
        )
            .into_response());
    }

    Ok(image_bytes_response(
        cover.bytes,
        &cover.mime,
        range_header,
        &etag,
        cache_control,
    ))
}

/// 构造图片字节响应，支持简单 `bytes=start-end` Range 与 HTTP 缓存头。
///
/// # 参数
/// - `bytes`：完整图片字节
/// - `mime`：Content-Type
/// - `range_header`：可选 Range 头
/// - `etag`：强 ETag 值
/// - `cache_control`：Cache-Control 策略
///
/// # 返回值
/// - `Response`：200 或 206 响应
fn image_bytes_response(
    bytes: Vec<u8>,
    mime: &str,
    range_header: Option<&str>,
    etag: &str,
    cache_control: &'static str,
) -> Response {
    let total = bytes.len() as u64;
    let content_type = HeaderValue::from_str(mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let etag_header = HeaderValue::from_str(etag).unwrap_or_else(|_| HeaderValue::from_static(""));
    let cache_header = HeaderValue::from_static(cache_control);

    if let Some(raw) = range_header {
        let Ok(Some(range)) = crate::api::library_stream::parse_byte_range_str(raw, total) else {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{total}"))],
            )
                .into_response();
        };
        let (start, end) = (range.start, range.end);
        let slice = bytes[start as usize..=end as usize].to_vec();
        let content_range = format!("bytes {start}-{end}/{total}");
        return (
            StatusCode::PARTIAL_CONTENT,
            [
                (header::CONTENT_TYPE, content_type),
                (
                    header::X_CONTENT_TYPE_OPTIONS,
                    HeaderValue::from_static("nosniff"),
                ),
                (
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&content_range)
                        .unwrap_or_else(|_| HeaderValue::from_static("bytes */0")),
                ),
                (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
                (header::ETAG, etag_header),
                (header::CACHE_CONTROL, cache_header),
                (
                    header::CONTENT_LENGTH,
                    HeaderValue::from_str(&slice.len().to_string())
                        .unwrap_or_else(|_| HeaderValue::from_static("0")),
                ),
            ],
            Body::from(slice),
        )
            .into_response();
    }

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
            (header::ETAG, etag_header),
            (header::CACHE_CONTROL, cache_header),
            (
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&total.to_string())
                    .unwrap_or_else(|_| HeaderValue::from_static("0")),
            ),
        ],
        Body::from(bytes),
    )
        .into_response()
}
