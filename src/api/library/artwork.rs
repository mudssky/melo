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
    })))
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
