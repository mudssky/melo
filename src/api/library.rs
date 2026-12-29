use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::repository::{LibraryRepository, LibraryRootRecord};
use crate::domain::library::scanner::{ScanMode, ScanOptions, ScanProgressSnapshot};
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
    let repo = LibraryRepository::new(state.settings.clone());
    let items = repo
        .list_artists()
        .await
        .map_err(ApiError::from)?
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
    let repo = LibraryRepository::new(state.settings.clone());
    let items = repo
        .list_albums()
        .await
        .map_err(ApiError::from)?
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
    let repo = LibraryRepository::new(state.settings.clone());
    let stats = repo.library_stats().await.map_err(ApiError::from)?;

    Ok(Json(ApiResponse::ok(LibraryStatsResponse {
        songs: stats.songs,
        artists: stats.artists,
        albums: stats.albums,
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

/// 内嵌标签编辑请求（仅提供需要更新的字段；遵循 `library.read_only` 保护）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct UpdateSongTagsRequest {
    /// 歌曲标题。
    #[serde(default)]
    pub title: Option<String>,
    /// 艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 流派。
    #[serde(default)]
    pub genre: Option<String>,
    /// 曲目号。
    #[serde(default)]
    pub track_no: Option<u32>,
    /// 碟片号。
    #[serde(default)]
    pub disc_no: Option<u32>,
    /// 歌词文本（支持带 `[mm:ss.xx]` 时间轴的 LRC 或纯文本）。
    #[serde(default)]
    pub lyrics: Option<String>,
}

/// 内嵌标签写回校验结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateSongTagsResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 回读校验后的标题。
    pub title: String,
    /// 回读校验后的艺人。
    pub artist: Option<String>,
    /// 回读校验后的专辑。
    pub album: Option<String>,
    /// 回读校验后的流派。
    pub genre: Option<String>,
    /// 回读校验后的曲目号。
    pub track_no: Option<u32>,
    /// 回读校验后的碟片号。
    pub disc_no: Option<u32>,
    /// 是否包含内嵌歌词。
    pub has_lyrics: bool,
    /// 歌词来源标识。
    pub lyrics_source_kind: String,
}

/// 原子写回歌曲音频文件本体的内嵌标签与 LRC 歌词，并同步更新曲库索引。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：目标歌曲 ID
/// - `req`：内嵌标签补丁
///
/// # 返回值
/// - `Result<Json<ApiResponse<UpdateSongTagsResponse>>, ApiError>`：回读验证后的最新标签摘要
#[utoipa::path(
    patch,
    path = "/api/library/songs/{id}/tags",
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    request_body = UpdateSongTagsRequest,
    responses(
        (status = 200, description = "原子写回并回读校验后的最新标签摘要", body = crate::api::response::ApiResponse<UpdateSongTagsResponse>)
    )
)]
pub async fn update_song_tags(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Json(req): Json<UpdateSongTagsRequest>,
) -> Result<Json<ApiResponse<UpdateSongTagsResponse>>, ApiError> {
    let patch = crate::domain::library::tag_writer::EmbeddedTagPatch {
        title: req.title,
        artist: req.artist,
        album: req.album,
        genre: req.genre,
        track_no: req.track_no,
        disc_no: req.disc_no,
        lyrics: req.lyrics,
        cover: None,
    };

    let verified = state
        .library
        .update_embedded_tags(song_id, &patch)
        .await
        .map_err(|err| {
            let msg = err.to_string();
            if msg.contains("library_read_only") {
                ApiError {
                    status: StatusCode::FORBIDDEN,
                    code: 1403,
                    msg,
                    data: None,
                }
            } else if msg.contains("song_not_found") {
                ApiError {
                    status: StatusCode::NOT_FOUND,
                    code: 1404,
                    msg,
                    data: None,
                }
            } else {
                ApiError::from(err)
            }
        })?;

    Ok(Json(ApiResponse::ok(UpdateSongTagsResponse {
        song_id,
        title: verified.title,
        artist: verified.artist,
        album: verified.album,
        genre: verified.genre,
        track_no: verified.track_no,
        disc_no: verified.disc_no,
        has_lyrics: verified.lyrics.is_some(),
        lyrics_source_kind: verified.lyrics_source_kind.as_str().to_string(),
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

    let repo = LibraryRepository::new(state.settings.clone());
    let record = repo
        .artwork_ref(&owner_kind, owner_id)
        .await
        .map_err(ApiError::from)?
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
    let etag_hash = cover.hash.clone().unwrap_or_else(|| {
        let digest = Sha1::digest(&cover.bytes);
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{byte:02x}");
        }
        hex
    });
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

/// 曲库根目录列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LibraryRootListResponse {
    /// 已注册的曲库根目录列表。
    pub items: Vec<LibraryRootRecord>,
}

/// 新增曲库根目录请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateLibraryRootRequest {
    /// 宿主机/服务端可见的绝对目录路径。
    pub path: String,
    /// 可选展示名称。
    pub name: Option<String>,
    /// 是否开启该目录只读保护（禁止内嵌标签/封面/歌词写回）。
    #[serde(default)]
    pub read_only: bool,
    /// 是否参与全库扫描（默认 true）。
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 更新曲库根目录请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateLibraryRootRequest {
    /// 可选更新展示名称（空字符串清空）。
    pub name: Option<String>,
    /// 可选更新只读保护开关。
    pub read_only: Option<bool>,
    /// 可选更新启用开关。
    pub enabled: Option<bool>,
}

/// 删除曲库根目录查询参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct DeleteLibraryRootQuery {
    /// 是否一并清理该目录下已索引歌曲（默认 false，绝不删除磁盘原文件）。
    #[serde(default)]
    pub prune_songs: bool,
}

/// 删除曲库根目录响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeleteLibraryRootResponse {
    /// 被删除的根目录 ID。
    pub id: i64,
    /// 同步从数据库移除的歌曲索引数。
    pub pruned_songs: u64,
}

/// 启动后台增量/全量扫描请求体。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct StartLibraryScanRequest {
    /// 可选指定单个根目录 ID；与 `path` 均留空时扫描全部已启用的根目录。
    pub root_id: Option<i64>,
    /// 可选指定临时扫描路径（若尚未注册且 `register_root = true` 则自动登记）。
    pub path: Option<String>,
    /// 扫描模式（`incremental` | `full`，默认 `incremental`）。
    #[serde(default)]
    pub mode: ScanMode,
    /// 扫描结束后是否清理磁盘缺失的失效索引（默认 true，受掉盘保护约束）。
    #[serde(default = "default_true")]
    pub prune_missing: bool,
    /// 当传入 `path` 时是否同步登记为持久化根目录（默认 false）。
    #[serde(default)]
    pub register_root: bool,
}

/// 取消扫描响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CancelLibraryScanResponse {
    /// 是否成功向运行中的任务发出取消信号。
    pub cancelled: bool,
}

/// 后台扫描状态查询响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LibraryScanStatusResponse {
    /// 当前是否正在执行扫描。
    pub running: bool,
    /// 当前或最近一次扫描快照（从未扫描过时为 `None`）。
    pub job: Option<ScanProgressSnapshot>,
}

fn default_true() -> bool {
    true
}

/// 列出全部已注册的曲库根目录。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRootListResponse>>, ApiError>`：根目录列表
#[utoipa::path(
    get,
    path = "/api/library/roots",
    responses(
        (status = 200, description = "曲库根目录列表", body = crate::api::response::ApiResponse<LibraryRootListResponse>)
    )
)]
pub async fn list_roots(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<LibraryRootListResponse>>, ApiError> {
    let items = state
        .library
        .repository()
        .list_library_roots()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(LibraryRootListResponse { items })))
}

/// 注册或更新一个曲库根目录。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：根目录参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRootRecord>>, ApiError>`：已持久化的根目录记录
#[utoipa::path(
    post,
    path = "/api/library/roots",
    request_body = CreateLibraryRootRequest,
    responses(
        (status = 200, description = "已注册或更新的曲库根目录", body = crate::api::response::ApiResponse<LibraryRootRecord>),
        (status = 400, description = "路径无效或不存在")
    )
)]
pub async fn create_root(
    State(state): State<AppState>,
    Json(request): Json<CreateLibraryRootRequest>,
) -> Result<Json<ApiResponse<LibraryRootRecord>>, ApiError> {
    let raw = request.path.trim();
    if raw.is_empty() {
        return Err(ApiError::invalid_request("library_root_path_empty"));
    }
    let path_obj = std::path::Path::new(raw);
    if !path_obj.exists() || !path_obj.is_dir() {
        return Err(ApiError::invalid_request("library_root_path_not_directory"));
    }
    let record = state
        .library
        .repository()
        .upsert_library_root(
            raw,
            request.name.as_deref(),
            request.read_only,
            request.enabled,
            false,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(record)))
}

/// 更新指定曲库根目录的名称、只读保护或启用状态。
///
/// # 参数
/// - `state`：应用状态
/// - `root_id`：根目录 ID
/// - `request`：更新内容
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRootRecord>>, ApiError>`：更新后的根目录
#[utoipa::path(
    patch,
    path = "/api/library/roots/{id}",
    params(("id" = i64, Path, description = "曲库根目录 ID")),
    request_body = UpdateLibraryRootRequest,
    responses(
        (status = 200, description = "更新后的曲库根目录", body = crate::api::response::ApiResponse<LibraryRootRecord>),
        (status = 404, description = "根目录不存在")
    )
)]
pub async fn update_root(
    State(state): State<AppState>,
    Path(root_id): Path<i64>,
    Json(request): Json<UpdateLibraryRootRequest>,
) -> Result<Json<ApiResponse<LibraryRootRecord>>, ApiError> {
    let name_update = request.name.as_deref().map(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    });
    let record = state
        .library
        .repository()
        .update_library_root(root_id, name_update, request.read_only, request.enabled)
        .await
        .map_err(|err| {
            let msg = err.to_string();
            if msg.contains("library_root_not_found") {
                ApiError {
                    status: StatusCode::NOT_FOUND,
                    code: 1404,
                    msg,
                    data: None,
                }
            } else {
                ApiError::from(err)
            }
        })?;
    Ok(Json(ApiResponse::ok(record)))
}

/// 删除一个已注册曲库根目录（可选清理其下歌曲索引，绝不删除磁盘原文件）。
///
/// # 参数
/// - `state`：应用状态
/// - `root_id`：根目录 ID
/// - `query`：是否同步清理歌曲索引
///
/// # 返回值
/// - `Result<Json<ApiResponse<DeleteLibraryRootResponse>>, ApiError>`：删除结果
#[utoipa::path(
    delete,
    path = "/api/library/roots/{id}",
    params(
        ("id" = i64, Path, description = "曲库根目录 ID"),
        DeleteLibraryRootQuery
    ),
    responses(
        (status = 200, description = "已删除曲库根目录", body = crate::api::response::ApiResponse<DeleteLibraryRootResponse>),
        (status = 404, description = "根目录不存在")
    )
)]
pub async fn delete_root(
    State(state): State<AppState>,
    Path(root_id): Path<i64>,
    Query(query): Query<DeleteLibraryRootQuery>,
) -> Result<Json<ApiResponse<DeleteLibraryRootResponse>>, ApiError> {
    let pruned_songs = state
        .library
        .repository()
        .delete_library_root(root_id, query.prune_songs)
        .await
        .map_err(|err| {
            let msg = err.to_string();
            if msg.contains("library_root_not_found") {
                ApiError {
                    status: StatusCode::NOT_FOUND,
                    code: 1404,
                    msg,
                    data: None,
                }
            } else {
                ApiError::from(err)
            }
        })?;
    Ok(Json(ApiResponse::ok(DeleteLibraryRootResponse {
        id: root_id,
        pruned_songs,
    })))
}

/// 启动非阻塞后台曲库扫描任务（支持按根目录 ID、指定路径或全部已启用目录执行增量/全量扫描）。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：扫描启动参数
///
/// # 返回值
/// - `Result<(StatusCode, Json<ApiResponse<ScanProgressSnapshot>>), ApiError>`：202 与初始任务快照
#[utoipa::path(
    post,
    path = "/api/library/scan/start",
    request_body = StartLibraryScanRequest,
    responses(
        (status = 202, description = "后台扫描任务已启动", body = crate::api::response::ApiResponse<ScanProgressSnapshot>),
        (status = 409, description = "已有扫描任务正在运行"),
        (status = 400, description = "没有可扫描的有效根目录")
    )
)]
pub async fn start_scan_job(
    State(state): State<AppState>,
    Json(request): Json<StartLibraryScanRequest>,
) -> Result<(StatusCode, Json<ApiResponse<ScanProgressSnapshot>>), ApiError> {
    let target_roots: Vec<std::path::PathBuf> = if let Some(root_id) = request.root_id {
        let root = state
            .library
            .repository()
            .get_library_root(root_id)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError {
                status: StatusCode::NOT_FOUND,
                code: 1404,
                msg: format!("library_root_not_found:{root_id}"),
                data: None,
            })?;
        vec![std::path::PathBuf::from(root.path)]
    } else if let Some(path) = request
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if request.register_root {
            let _ = state
                .library
                .repository()
                .upsert_library_root(path, None, false, true, false)
                .await;
        }
        vec![std::path::PathBuf::from(path)]
    } else {
        let roots = state
            .library
            .repository()
            .list_library_roots()
            .await
            .map_err(ApiError::from)?;
        roots
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| std::path::PathBuf::from(r.path))
            .collect()
    };

    if target_roots.is_empty() {
        return Err(ApiError::invalid_request("no_enabled_library_roots"));
    }

    let options = ScanOptions {
        mode: request.mode,
        prune_missing: request.prune_missing,
        concurrency: state.settings.library.scan_concurrency,
    };

    let snapshot = state
        .scan_manager
        .start_background_scan(
            state.library.clone(),
            Some(state.runtime_tasks_store()),
            target_roots,
            options,
        )
        .map_err(|err| {
            let msg = err.to_string();
            if msg.contains("library_scan_already_running") {
                ApiError {
                    status: StatusCode::CONFLICT,
                    code: 1409,
                    msg,
                    data: None,
                }
            } else {
                ApiError::from(err)
            }
        })?;

    Ok((StatusCode::ACCEPTED, Json(ApiResponse::ok(snapshot))))
}

/// 查询当前或最近一次后台曲库扫描任务的进度与错误摘要。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<LibraryScanStatusResponse>>`：扫描状态快照
#[utoipa::path(
    get,
    path = "/api/library/scan/status",
    responses(
        (status = 200, description = "后台扫描任务状态", body = crate::api::response::ApiResponse<LibraryScanStatusResponse>)
    )
)]
pub async fn scan_status(
    State(state): State<AppState>,
) -> Json<ApiResponse<LibraryScanStatusResponse>> {
    Json(ApiResponse::ok(LibraryScanStatusResponse {
        running: state.scan_manager.is_running(),
        job: state.scan_manager.snapshot(),
    }))
}

/// 取消当前正在运行的后台曲库扫描任务。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<CancelLibraryScanResponse>>`：取消结果
#[utoipa::path(
    post,
    path = "/api/library/scan/cancel",
    responses(
        (status = 200, description = "取消扫描信号已发送", body = crate::api::response::ApiResponse<CancelLibraryScanResponse>)
    )
)]
pub async fn cancel_scan(
    State(state): State<AppState>,
) -> Json<ApiResponse<CancelLibraryScanResponse>> {
    Json(ApiResponse::ok(CancelLibraryScanResponse {
        cancelled: state.scan_manager.cancel(),
    }))
}
