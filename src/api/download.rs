//! YouTube / Bilibili 媒体下载控制面与曲目弹幕 / MV 伴随视频 HTTP 接口。

use std::path::PathBuf;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::core::db::connection::connect;
use crate::daemon::app::AppState;
use crate::domain::download::{
    DownloadProbeResponse, DownloaderStatusResponse, MediaDownloadTaskListResponse,
    MediaDownloadTaskRecord, SongDanmakuResponse, SubmitDownloadRequest, SubmitDownloadResponse,
    build_downloader_status, ensure_default_download_root, find_song_danmaku_path,
    find_song_mv_path, list_download_tasks, parse_bilibili_danmaku_xml, probe_media_url,
    retry_download_task, submit_download_request,
};
use crate::domain::tools::{default_download_dir, inspect_system_tools, resolve_ytdlp_bin};

/// 链接预解析请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProbeDownloadApiRequest {
    /// 待解析的视频或合集 URL（YouTube / Bilibili 等）。
    pub url: String,
}

/// 下载任务列表查询参数。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct ListDownloadTasksQuery {
    /// 返回条数上限（默认 50，最大 200）。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 查询宿主机 `yt-dlp` 与 `ffmpeg` 工具链可用状态，并确保独立隔离默认下载根 `{data_dir}/downloads` 就绪。
#[utoipa::path(
    get,
    path = "/api/downloads/status",
    responses(
        (status = 200, description = "下载工具链与默认下载根状态", body = crate::api::response::ApiResponse<DownloaderStatusResponse>)
    )
)]
pub async fn downloader_status(
    State(state): State<AppState>,
) -> Json<ApiResponse<DownloaderStatusResponse>> {
    let settings = state.library.settings();
    let tools = inspect_system_tools(settings).await;
    let default_dir = default_download_dir(settings);
    let default_root_id = ensure_default_download_root(&state)
        .await
        .ok()
        .map(|root| root.id);
    Json(ApiResponse::ok(build_downloader_status(
        &tools,
        &default_dir,
        default_root_id,
    )))
}

/// 预解析视频/合集链接，返回标题、UP主、封面、分 P 列表、字幕轨与弹幕支持情况。
#[utoipa::path(
    post,
    path = "/api/downloads/probe",
    request_body = ProbeDownloadApiRequest,
    responses(
        (status = 200, description = "预解析结果", body = crate::api::response::ApiResponse<DownloadProbeResponse>)
    )
)]
pub async fn probe_download(
    State(state): State<AppState>,
    Json(req): Json<ProbeDownloadApiRequest>,
) -> Result<Json<ApiResponse<DownloadProbeResponse>>, ApiError> {
    let proxy = state.settings.plugins.proxy_url.as_deref();
    let (ytdlp_bin, _) = resolve_ytdlp_bin(state.library.settings());
    let resp = probe_media_url(&req.url, &ytdlp_bin, proxy)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 提交单曲或分 P/合集媒体下载任务至 JobLoom 后台队列。
#[utoipa::path(
    post,
    path = "/api/downloads/submit",
    request_body = SubmitDownloadRequest,
    responses(
        (status = 200, description = "已受理的下载任务", body = crate::api::response::ApiResponse<SubmitDownloadResponse>)
    )
)]
pub async fn submit_download(
    State(state): State<AppState>,
    Json(req): Json<SubmitDownloadRequest>,
) -> Result<Json<ApiResponse<SubmitDownloadResponse>>, ApiError> {
    let resp = submit_download_request(&state, &req)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 查询最近的下载任务列表与实时阶段进度。
#[utoipa::path(
    get,
    path = "/api/downloads/tasks",
    params(ListDownloadTasksQuery),
    responses(
        (status = 200, description = "下载任务列表", body = crate::api::response::ApiResponse<MediaDownloadTaskListResponse>)
    )
)]
pub async fn list_tasks(
    State(state): State<AppState>,
    Query(query): Query<ListDownloadTasksQuery>,
) -> Result<Json<ApiResponse<MediaDownloadTaskListResponse>>, ApiError> {
    let resp = list_download_tasks(state.library.settings(), query.limit.unwrap_or(50))
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 重试一条失败的下载任务。
#[utoipa::path(
    post,
    path = "/api/downloads/tasks/{id}/retry",
    params(("id" = String, Path, description = "下载任务 ID")),
    responses(
        (status = 200, description = "已重新入队的下载任务", body = crate::api::response::ApiResponse<MediaDownloadTaskRecord>)
    )
)]
pub async fn retry_task(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
) -> Result<Json<ApiResponse<MediaDownloadTaskRecord>>, ApiError> {
    let record = retry_download_task(&state, task_id.trim())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(record)))
}

/// 读取曲目的伴随 B 站弹幕（`.danmaku.xml` 解析为紧凑 JSON）与 MV 视频存在状态。
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/danmaku",
    params(("id" = i64, Path, description = "歌曲 ID")),
    responses(
        (status = 200, description = "曲目弹幕与 MV 状态", body = crate::api::response::ApiResponse<SongDanmakuResponse>),
        (status = 404, description = "歌曲不存在")
    )
)]
pub async fn get_song_danmaku(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
) -> Result<Json<ApiResponse<SongDanmakuResponse>>, ApiError> {
    let song_path = load_song_path(&state, song_id).await?;
    let has_mv = find_song_mv_path(&song_path).is_some();
    let dm_path = find_song_danmaku_path(&song_path);

    let (has_danmaku, items) = match dm_path {
        Some(path) => match tokio::fs::read_to_string(&path).await {
            Ok(raw) => {
                let parsed = parse_bilibili_danmaku_xml(&raw);
                (true, parsed)
            }
            Err(_) => (false, Vec::new()),
        },
        None => (false, Vec::new()),
    };

    Ok(Json(ApiResponse::ok(SongDanmakuResponse {
        song_id,
        has_danmaku,
        has_mv,
        total: items.len(),
        items,
    })))
}

/// 流式返回曲目的伴随 MV 视频文件（支持 HTTP Range 拖拽 Seek 与短期媒体票据）。
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/mv",
    params(("id" = i64, Path, description = "歌曲 ID")),
    responses(
        (status = 200, description = "MV 视频流"),
        (status = 206, description = "MV 视频分段流"),
        (status = 404, description = "歌曲或 MV 伴随文件不存在")
    )
)]
pub async fn stream_song_mv(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let song_path = load_song_path(&state, song_id).await?;
    let mv_path =
        find_song_mv_path(&song_path).ok_or_else(|| ApiError::not_found("song_mv_not_found"))?;

    let meta = tokio::fs::metadata(&mv_path)
        .await
        .map_err(|_| ApiError::not_found("song_mv_not_found"))?;
    let file_len = meta.len();
    let mime = match mv_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4")
        .to_ascii_lowercase()
        .as_str()
    {
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        _ => "video/mp4",
    };

    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| parse_single_byte_range(raw, file_len));

    let (status, start, end) = match range {
        Some((s, e)) => (StatusCode::PARTIAL_CONTENT, s, e),
        None => (StatusCode::OK, 0, file_len.saturating_sub(1)),
    };
    let chunk_len = if file_len == 0 {
        0
    } else {
        end.saturating_sub(start).saturating_add(1)
    };

    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, max-age=3600, no-transform")
        .header(header::CONTENT_LENGTH, chunk_len);
    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{file_len}"),
        );
    }

    if method == Method::HEAD || chunk_len == 0 {
        return builder
            .body(Body::empty())
            .map_err(|err| ApiError::internal(err.to_string()));
    }

    let mut file = tokio::fs::File::open(&mv_path)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    if start > 0 {
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(|err| ApiError::internal(err.to_string()))?;
    }
    let limited = file.take(chunk_len);
    let stream = ReaderStream::with_capacity(limited, 64 * 1024);
    builder
        .body(Body::from_stream(stream))
        .map_err(|err| ApiError::internal(err.to_string()))
}

async fn load_song_path(state: &AppState, song_id: i64) -> Result<PathBuf, ApiError> {
    let pool = connect(state.library.settings())
        .await
        .map_err(ApiError::from)?;
    let path: Option<String> = sqlx::query_scalar("SELECT path FROM songs WHERE id = ? LIMIT 1")
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    path.map(PathBuf::from)
        .ok_or_else(|| ApiError::not_found(format!("song_not_found:{song_id}")))
}

fn parse_single_byte_range(raw: &str, file_len: u64) -> Option<(u64, u64)> {
    if file_len == 0 {
        return None;
    }
    let spec = raw.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (start_str, end_str) = spec.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();
    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = file_len.saturating_sub(suffix);
        return Some((start, file_len - 1));
    }
    let start: u64 = start_str.parse().ok()?;
    if start >= file_len {
        return None;
    }
    let end = if end_str.is_empty() {
        file_len - 1
    } else {
        end_str.parse::<u64>().ok()?.min(file_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}
