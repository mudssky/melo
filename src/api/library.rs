use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::core::db::connection::connect;
use crate::core::db::entities::{albums, artists, artwork_refs, songs};
use crate::daemon::app::AppState;
use crate::domain::library::repository::LibraryRepository;
use crate::domain::library::service::LibraryService;
use crate::domain::playlist::query::SmartQuery;

/// 默认分页大小。
const DEFAULT_LIMIT: u32 = 50;

/// 扫描请求体。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryScanRequest {
    /// 待扫描的根路径。
    pub path: String,
}

/// 扫描响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryScanResponse {
    /// 实际扫描的根路径。
    pub path: String,
    /// 扫描后库中的歌曲总数。
    pub song_count: usize,
}

/// 分页查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibraryPageQuery {
    /// 返回条数上限。
    pub limit: Option<u32>,
    /// 跳过条数。
    pub offset: Option<u32>,
}

/// 搜索查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibrarySearchQuery {
    /// SmartQuery 自由文本 / 字段过滤。
    pub query: String,
    /// 返回条数上限。
    pub limit: Option<u32>,
    /// 跳过条数。
    pub offset: Option<u32>,
}

/// 最近播放查询参数。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema, IntoParams)]
pub struct LibraryRecentQuery {
    /// 返回条数上限（默认 50，最大 500）。
    pub limit: Option<u32>,
}

/// 最近播放单项。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryRecentItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家。
    pub artist: Option<String>,
    /// 专辑。
    pub album: Option<String>,
    /// 最近播放时间。
    pub played_at: String,
    /// 时长秒。
    pub duration_seconds: Option<f64>,
    /// 文件路径。
    pub path: String,
    /// 可选来源。
    pub source: Option<String>,
}

/// 最近播放列表响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryRecentResponse {
    /// 按 played_at 倒序的条目。
    pub items: Vec<LibraryRecentItem>,
}

/// 歌曲摘要。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibrarySongSummary {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家名（可能为空）。
    pub artist: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
}

/// 歌曲详情。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibrarySongDetail {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 文件路径。
    pub path: String,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词原文。
    pub lyrics: Option<String>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
}

/// 分页歌曲列表。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibrarySongPage {
    /// 当前页条目。
    pub items: Vec<LibrarySongSummary>,
    /// 命中总数。
    pub total: usize,
    /// 实际 limit。
    pub limit: u32,
    /// 实际 offset。
    pub offset: u32,
}

/// 艺术家摘要。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryArtistItem {
    /// 艺术家 ID。
    pub id: i64,
    /// 名称。
    pub name: String,
}

/// 专辑摘要。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryAlbumItem {
    /// 专辑 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 年份。
    pub year: Option<i32>,
}

/// 库统计。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryStatsResponse {
    /// 歌曲数。
    pub songs: u64,
    /// 艺术家数。
    pub artists: u64,
    /// 专辑数。
    pub albums: u64,
}

/// organize 请求体。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct LibraryOrganizeRequest {
    /// 可选：仅处理指定歌曲。
    pub song_id: Option<i64>,
    /// 可选：仅保留命中该规则名的预览行。
    pub rule: Option<String>,
}

/// organize 预览行。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryOrganizePreviewItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 命中规则名。
    pub rule_name: String,
    /// 原始路径。
    pub source_path: String,
    /// 目标路径。
    pub target_path: String,
    /// 目标已存在冲突。
    pub conflict: bool,
    /// 无需移动（同路径或源缺失）。
    pub skipped: bool,
}

/// organize 预览汇总。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryOrganizeSummary {
    /// 预览总行数。
    pub total: usize,
    /// 可移动行数（无冲突且不跳过）。
    pub movable: usize,
    /// 冲突行数。
    pub conflicts: usize,
    /// 跳过行数。
    pub skipped: usize,
}

/// organize 预览响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryOrganizePreviewResponse {
    /// 预览行列表。
    pub items: Vec<LibraryOrganizePreviewItem>,
    /// 汇总统计。
    pub summary: LibraryOrganizeSummary,
}

/// organize 单文件失败。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryOrganizeFailureItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 源路径。
    pub source_path: String,
    /// 目标路径。
    pub target_path: String,
    /// 错误原因。
    pub error: String,
}

/// organize 执行响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryOrganizeApplyResponse {
    /// 实际移动成功数。
    pub applied: usize,
    /// 跳过数。
    pub skipped: usize,
    /// 文件级失败列表。
    pub failed: Vec<LibraryOrganizeFailureItem>,
}

/// 时间轴歌词行。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct TimedLyricLineResponse {
    /// 时间戳（秒）。
    pub timestamp_seconds: f64,
    /// 歌词文本。
    pub text: String,
}

/// 歌词响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct LibraryLyricsResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 纯文本歌词（兼容字段，等同 plain）。
    pub lyrics: Option<String>,
    /// 纯文本歌词。
    pub plain: Option<String>,
    /// 时间轴歌词。
    pub timed: Vec<TimedLyricLineResponse>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
}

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

/// 规范化分页参数。
///
/// # 参数
/// - `limit`：可选 limit
/// - `offset`：可选 offset
///
/// # 返回值
/// - `(u32, u32)`：规范化后的 (limit, offset)
fn normalize_page(limit: Option<u32>, offset: Option<u32>) -> (u32, u32) {
    let limit = limit.unwrap_or(DEFAULT_LIMIT).max(1);
    let offset = offset.unwrap_or(0);
    (limit, offset)
}

/// 将歌曲摘要列表裁剪为分页结果。
///
/// # 参数
/// - `items`：完整摘要列表
/// - `limit`：页大小
/// - `offset`：偏移
///
/// # 返回值
/// - `LibrarySongPage`：分页响应
fn page_songs(items: Vec<LibrarySongSummary>, limit: u32, offset: u32) -> LibrarySongPage {
    let total = items.len();
    let start = (offset as usize).min(total);
    let end = (start + limit as usize).min(total);
    LibrarySongPage {
        items: items[start..end].to_vec(),
        total,
        limit,
        offset,
    }
}

/// 触发媒体库扫描。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：扫描请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryScanResponse>>, ApiError>`：扫描结果
#[utoipa::path(
    post,
    path = "/api/library/scan",
    request_body = LibraryScanRequest,
    responses(
        (status = 200, description = "扫描完成", body = crate::api::response::ApiResponse<LibraryScanResponse>)
    )
)]
pub async fn scan(
    State(state): State<AppState>,
    Json(request): Json<LibraryScanRequest>,
) -> Result<Json<ApiResponse<LibraryScanResponse>>, ApiError> {
    let path = request.path.trim();
    if path.is_empty() {
        return Err(ApiError::invalid_request("scan_path_empty"));
    }

    let root = std::path::PathBuf::from(path);
    state
        .library
        .scan_paths(std::slice::from_ref(&root))
        .await
        .map_err(ApiError::from)?;

    let song_count = state
        .library
        .list_songs()
        .await
        .map_err(ApiError::from)?
        .len();

    Ok(Json(ApiResponse::ok(LibraryScanResponse {
        path: root.to_string_lossy().into_owned(),
        song_count,
    })))
}

/// 分页列出歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：分页参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibrarySongPage>>, ApiError>`：歌曲分页
#[utoipa::path(
    get,
    path = "/api/library/songs",
    params(LibraryPageQuery),
    responses(
        (status = 200, description = "歌曲分页列表", body = crate::api::response::ApiResponse<LibrarySongPage>)
    )
)]
pub async fn list_songs(
    State(state): State<AppState>,
    Query(query): Query<LibraryPageQuery>,
) -> Result<Json<ApiResponse<LibrarySongPage>>, ApiError> {
    let (limit, offset) = normalize_page(query.limit, query.offset);
    let items = state
        .library
        .list_songs()
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|song| LibrarySongSummary {
            id: song.id,
            title: song.title,
            artist: song.artist,
            duration_seconds: song.duration_seconds,
            lyrics_source_kind: song.lyrics_source_kind,
        })
        .collect::<Vec<_>>();

    Ok(Json(ApiResponse::ok(page_songs(items, limit, offset))))
}

/// 查询单曲详情。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibrarySongDetail>>, ApiError>`：歌曲详情
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    responses(
        (status = 200, description = "歌曲详情", body = crate::api::response::ApiResponse<LibrarySongDetail>)
    )
)]
pub async fn show_song(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
) -> Result<Json<ApiResponse<LibrarySongDetail>>, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let record = repo
        .track_content(song_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError {
            status: axum::http::StatusCode::NOT_FOUND,
            code: 1404,
            msg: format!("song_not_found:{song_id}"),
            data: None,
        })?;

    Ok(Json(ApiResponse::ok(LibrarySongDetail {
        id: record.song_id,
        title: record.title,
        path: record.path,
        duration_seconds: record.duration_seconds,
        lyrics: record.lyrics,
        lyrics_source_kind: record.lyrics_source_kind,
    })))
}

/// 列出艺术家。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<Vec<LibraryArtistItem>>>, ApiError>`：艺术家列表
#[utoipa::path(
    get,
    path = "/api/library/artists",
    responses(
        (status = 200, description = "艺术家列表", body = crate::api::response::ApiResponse<Vec<LibraryArtistItem>>)
    )
)]
pub async fn list_artists(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Vec<LibraryArtistItem>>>, ApiError> {
    let connection = connect(&state.settings).await.map_err(ApiError::from)?;
    let models = artists::Entity::find()
        .order_by_asc(artists::Column::Name)
        .all(&connection)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;

    let items = models
        .into_iter()
        .map(|model| LibraryArtistItem {
            id: model.id,
            name: model.name,
        })
        .collect();
    Ok(Json(ApiResponse::ok(items)))
}

/// 列出专辑。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<Vec<LibraryAlbumItem>>>, ApiError>`：专辑列表
#[utoipa::path(
    get,
    path = "/api/library/albums",
    responses(
        (status = 200, description = "专辑列表", body = crate::api::response::ApiResponse<Vec<LibraryAlbumItem>>)
    )
)]
pub async fn list_albums(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Vec<LibraryAlbumItem>>>, ApiError> {
    let connection = connect(&state.settings).await.map_err(ApiError::from)?;
    let models = albums::Entity::find()
        .order_by_asc(albums::Column::Title)
        .all(&connection)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;

    let items = models
        .into_iter()
        .map(|model| LibraryAlbumItem {
            id: model.id,
            title: model.title,
            year: model.year,
        })
        .collect();
    Ok(Json(ApiResponse::ok(items)))
}

/// SmartQuery 搜索歌曲。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：搜索参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibrarySongPage>>, ApiError>`：搜索分页结果
#[utoipa::path(
    get,
    path = "/api/library/search",
    params(LibrarySearchQuery),
    responses(
        (status = 200, description = "搜索结果", body = crate::api::response::ApiResponse<LibrarySongPage>)
    )
)]
pub async fn search(
    State(state): State<AppState>,
    Query(query): Query<LibrarySearchQuery>,
) -> Result<Json<ApiResponse<LibrarySongPage>>, ApiError> {
    let (limit, offset) = normalize_page(query.limit, query.offset);
    let smart = SmartQuery::parse(&query.query).map_err(ApiError::from)?;
    let repo = LibraryRepository::new(state.settings.clone());
    let items = repo
        .list_by_query(&smart)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|song| LibrarySongSummary {
            id: song.id,
            title: song.title,
            artist: song.artist,
            duration_seconds: song.duration_seconds,
            lyrics_source_kind: song.lyrics_source_kind,
        })
        .collect::<Vec<_>>();

    Ok(Json(ApiResponse::ok(page_songs(items, limit, offset))))
}

/// 返回库统计。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryStatsResponse>>, ApiError>`：统计结果
#[utoipa::path(
    get,
    path = "/api/library/stats",
    responses(
        (status = 200, description = "库统计", body = crate::api::response::ApiResponse<LibraryStatsResponse>)
    )
)]
pub async fn stats(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<LibraryStatsResponse>>, ApiError> {
    let connection = connect(&state.settings).await.map_err(ApiError::from)?;
    let songs = songs::Entity::find()
        .count(&connection)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let artists = artists::Entity::find()
        .count(&connection)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let albums = albums::Entity::find()
        .count(&connection)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;

    Ok(Json(ApiResponse::ok(LibraryStatsResponse {
        songs,
        artists,
        albums,
    })))
}

/// 列出最近播放（按 played_at 倒序）。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：limit
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRecentResponse>>, ApiError>`：最近列表
#[utoipa::path(
    get,
    path = "/api/library/recent",
    params(LibraryRecentQuery),
    responses(
        (status = 200, description = "最近播放列表", body = crate::api::response::ApiResponse<LibraryRecentResponse>)
    )
)]
pub async fn list_recent(
    State(state): State<AppState>,
    Query(query): Query<LibraryRecentQuery>,
) -> Result<Json<ApiResponse<LibraryRecentResponse>>, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT) as usize;
    let repo =
        crate::domain::library::play_history::PlayHistoryRepository::new(state.settings.clone());
    let items = repo
        .list_recent(limit)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|item| LibraryRecentItem {
            song_id: item.song_id,
            title: item.title,
            artist: item.artist,
            album: item.album,
            played_at: item.played_at,
            duration_seconds: item.duration_seconds,
            path: item.path,
            source: item.source,
        })
        .collect();
    Ok(Json(ApiResponse::ok(LibraryRecentResponse { items })))
}

/// 预览 organize 结果。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：organize 请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryOrganizePreviewResponse>>, ApiError>`：预览结果
#[utoipa::path(
    post,
    path = "/api/library/organize/preview",
    request_body = LibraryOrganizeRequest,
    responses(
        (status = 200, description = "organize 预览", body = crate::api::response::ApiResponse<LibraryOrganizePreviewResponse>)
    )
)]
pub async fn organize_preview(
    State(state): State<AppState>,
    Json(request): Json<LibraryOrganizeRequest>,
) -> Result<Json<ApiResponse<LibraryOrganizePreviewResponse>>, ApiError> {
    let mut items = state
        .library
        .preview_organize(request.song_id)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|row| LibraryOrganizePreviewItem {
            song_id: row.song_id,
            rule_name: row.rule_name,
            source_path: row.source_path,
            target_path: row.target_path,
            conflict: row.conflict,
            skipped: row.skipped,
        })
        .collect::<Vec<_>>();

    if let Some(rule) = request
        .rule
        .as_ref()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        items.retain(|item| item.rule_name == rule);
    }

    let summary = LibraryOrganizeSummary {
        total: items.len(),
        movable: items
            .iter()
            .filter(|item| !item.conflict && !item.skipped)
            .count(),
        conflicts: items.iter().filter(|item| item.conflict).count(),
        skipped: items.iter().filter(|item| item.skipped).count(),
    };

    Ok(Json(ApiResponse::ok(LibraryOrganizePreviewResponse {
        items,
        summary,
    })))
}

/// 执行 organize（逐文件；失败进入 failed 列表，不中断整批）。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：organize 请求
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryOrganizeApplyResponse>>, ApiError>`：执行结果
#[utoipa::path(
    post,
    path = "/api/library/organize/apply",
    request_body = LibraryOrganizeRequest,
    responses(
        (status = 200, description = "organize 已执行", body = crate::api::response::ApiResponse<LibraryOrganizeApplyResponse>)
    )
)]
pub async fn organize_apply(
    State(state): State<AppState>,
    Json(request): Json<LibraryOrganizeRequest>,
) -> Result<Json<ApiResponse<LibraryOrganizeApplyResponse>>, ApiError> {
    let result = state
        .library
        .apply_organize(request.song_id, request.rule.as_deref())
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ApiResponse::ok(LibraryOrganizeApplyResponse {
        applied: result.applied,
        skipped: result.skipped,
        failed: result
            .failed
            .into_iter()
            .map(|item| LibraryOrganizeFailureItem {
                song_id: item.song_id,
                source_path: item.source_path,
                target_path: item.target_path,
                error: item.error,
            })
            .collect(),
    })))
}

/// 返回歌曲歌词。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryLyricsResponse>>, ApiError>`：歌词结果
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/lyrics",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    responses(
        (status = 200, description = "歌曲歌词", body = crate::api::response::ApiResponse<LibraryLyricsResponse>)
    )
)]
pub async fn song_lyrics(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
) -> Result<Json<ApiResponse<LibraryLyricsResponse>>, ApiError> {
    let service = LibraryService::with_lofty(state.settings.clone());
    let view = service.song_lyrics(song_id).await.map_err(|err| {
        let msg = err.to_string();
        if msg.starts_with("song_not_found:") {
            ApiError {
                status: axum::http::StatusCode::NOT_FOUND,
                code: 1404,
                msg,
                data: None,
            }
        } else {
            ApiError::from(err)
        }
    })?;

    Ok(Json(ApiResponse::ok(LibraryLyricsResponse {
        song_id: view.song_id,
        lyrics: view.plain.clone(),
        plain: view.plain,
        timed: view
            .timed
            .into_iter()
            .map(|line| TimedLyricLineResponse {
                timestamp_seconds: line.timestamp_seconds,
                text: line.text,
            })
            .collect(),
        lyrics_source_kind: view.lyrics_source_kind,
    })))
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

    let connection = connect(&state.settings).await.map_err(ApiError::from)?;
    let record = artwork_refs::Entity::find()
        .filter(artwork_refs::Column::OwnerKind.eq(owner_kind.clone()))
        .filter(artwork_refs::Column::OwnerId.eq(owner_id))
        .one(&connection)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or_else(|| ApiError {
            status: axum::http::StatusCode::NOT_FOUND,
            code: 1404,
            msg: format!("artwork_not_found:{owner_kind}:{owner_id}"),
            data: None,
        })?;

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
    params(
        ("id" = i64, Path, description = "歌曲 ID"),
        LibrarySongArtworkQuery
    ),
    responses(
        (status = 200, description = "封面图片字节"),
        (status = 206, description = "封面图片字节（Range）"),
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
        .ok_or_else(|| ApiError {
            status: StatusCode::NOT_FOUND,
            code: 1404,
            msg: format!("artwork_not_found:song:{song_id}"),
            data: None,
        })?;

    let range_header = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());
    Ok(image_bytes_response(cover.bytes, &cover.mime, range_header))
}

/// 构造图片字节响应，支持简单 `bytes=start-end` Range。
///
/// # 参数
/// - `bytes`：完整图片字节
/// - `mime`：Content-Type
/// - `range_header`：可选 Range 头
///
/// # 返回值
/// - `Response`：200 或 206 响应
fn image_bytes_response(bytes: Vec<u8>, mime: &str, range_header: Option<&str>) -> Response {
    let total = bytes.len() as u64;
    let content_type = HeaderValue::from_str(mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));

    if let Some(range) = range_header.and_then(parse_bytes_range) {
        let (start, end_inclusive) = clamp_range(range, total);
        if start >= total {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{total}"))],
            )
                .into_response();
        }
        let end = end_inclusive.min(total.saturating_sub(1));
        let slice = bytes[start as usize..=end as usize].to_vec();
        let content_range = format!("bytes {start}-{end}/{total}");
        return (
            StatusCode::PARTIAL_CONTENT,
            [
                (header::CONTENT_TYPE, content_type),
                (
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&content_range)
                        .unwrap_or_else(|_| HeaderValue::from_static("bytes */0")),
                ),
                (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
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
            (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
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

/// 解析 `bytes=start-end` Range（仅支持单段）。
///
/// # 参数
/// - `header`：Range 头值
///
/// # 返回值
/// - `Option<(u64, Option<u64>)>`：start 与可选 end
fn parse_bytes_range(header: &str) -> Option<(u64, Option<u64>)> {
    let header = header.trim();
    let rest = header.strip_prefix("bytes=")?;
    // 多段 Range 暂不支持
    if rest.contains(',') {
        return None;
    }
    let (start_text, end_text) = rest.split_once('-')?;
    if start_text.is_empty() {
        // suffix form bytes=-N：取末尾 N 字节，这里简化为从 0 开始
        let suffix: u64 = end_text.parse().ok()?;
        return Some((0, Some(suffix.saturating_sub(1))));
    }
    let start: u64 = start_text.parse().ok()?;
    let end = if end_text.is_empty() {
        None
    } else {
        Some(end_text.parse().ok()?)
    };
    Some((start, end))
}

/// 将 Range 夹紧到文件长度。
///
/// # 参数
/// - `range`：解析后的 start/end
/// - `total`：总字节数
///
/// # 返回值
/// - `(u64, u64)`：夹紧后的 inclusive 区间
fn clamp_range(range: (u64, Option<u64>), total: u64) -> (u64, u64) {
    let (start, end) = range;
    let end = end.unwrap_or_else(|| total.saturating_sub(1));
    (start, end)
}
