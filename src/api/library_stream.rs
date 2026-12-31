use std::io::SeekFrom;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::repository::LibraryRepository;
use crate::domain::library::transcode::{
    PrewarmStatus, StreamFormat, StreamQuality, StreamResolution, TranscodeRequest,
};

#[cfg(test)]
mod tests;

/// 解析后的单段字节 Range。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    /// 起始字节（含）。
    pub start: u64,
    /// 结束字节（含）。
    pub end: u64,
}

impl ByteRange {
    /// 计算区间长度。
    ///
    /// # 返回值
    /// - `u64`：字节数
    pub fn byte_len(self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }
}

/// 校验并规范化库内音频路径，拒绝路径穿越。
///
/// 规则：
/// - 拒绝空路径
/// - 拒绝包含 `..` 组件的路径
/// - 普通文件和符号链接检查由随后打开的同一文件句柄完成
///
/// # 参数
/// - `stored_path`：数据库中的歌曲路径
///
/// # 返回值
/// - `Ok(PathBuf)`：通过词法检查的路径，必须使用 safe_file 打开
/// - `Err(ApiError)`：非法路径或文件不存在
pub fn resolve_safe_audio_path(stored_path: &str) -> Result<PathBuf, ApiError> {
    let trimmed = stored_path.trim();
    if trimmed.is_empty() {
        return Err(ApiError::invalid_request("stream_path_empty"));
    }

    let path = Path::new(stored_path);
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(ApiError {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg: "stream_path_traversal".to_string(),
            data: None,
        });
    }

    if path.symlink_metadata().is_ok_and(|m| m.is_symlink()) {
        return Err(ApiError {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg: "stream_path_forbidden".into(),
            data: None,
        });
    }
    if !path.exists() {
        return Err(ApiError::not_found("stream_file_missing"));
    }
    Ok(path.to_owned())
}

/// 解析 `Range: bytes=...` 请求头。
///
/// 仅支持单段字节区间；多段 Range 返回 invalid。
///
/// # 参数
/// - `headers`：请求头
/// - `file_size`：文件总字节数
///
/// # 返回值
/// - `Ok(None)`：无 Range，返回整文件
/// - `Ok(Some(ByteRange))`：合法区间
/// - `Err(ApiError)`：非法 Range（416）
pub fn parse_byte_range(
    headers: &HeaderMap,
    file_size: u64,
) -> Result<Option<ByteRange>, ApiError> {
    let Some(value) = headers.get(header::RANGE) else {
        return Ok(None);
    };
    let raw = value
        .to_str()
        .map_err(|_| range_not_satisfiable(file_size))?;
    parse_byte_range_str(raw, file_size)
}

/// 解析 Range 字符串（可单测）。
///
/// # 参数
/// - `raw`：如 `bytes=0-99`
/// - `file_size`：文件总字节数
///
/// # 返回值
/// - `Ok(None)`：空字符串视为无 Range
/// - `Ok(Some(ByteRange))`：合法区间
/// - `Err(ApiError)`：非法 Range
pub fn parse_byte_range_str(raw: &str, file_size: u64) -> Result<Option<ByteRange>, ApiError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }

    let Some(spec) = raw.strip_prefix("bytes=") else {
        return Err(range_not_satisfiable(file_size));
    };

    // 不支持多段 Range
    if spec.contains(',') {
        return Err(range_not_satisfiable(file_size));
    }

    if file_size == 0 {
        return Err(range_not_satisfiable(file_size));
    }

    let Some((start_raw, end_raw)) = spec.split_once('-') else {
        return Err(range_not_satisfiable(file_size));
    };

    let range = if start_raw.is_empty() {
        // bytes=-N：末尾 N 字节
        let suffix = end_raw
            .parse::<u64>()
            .map_err(|_| range_not_satisfiable(file_size))?;
        if suffix == 0 {
            return Err(range_not_satisfiable(file_size));
        }
        let len = suffix.min(file_size);
        let start = file_size - len;
        ByteRange {
            start,
            end: file_size - 1,
        }
    } else {
        let start = start_raw
            .parse::<u64>()
            .map_err(|_| range_not_satisfiable(file_size))?;
        if start >= file_size {
            return Err(range_not_satisfiable(file_size));
        }
        let end = if end_raw.is_empty() {
            file_size - 1
        } else {
            let end = end_raw
                .parse::<u64>()
                .map_err(|_| range_not_satisfiable(file_size))?;
            end.min(file_size - 1)
        };
        if end < start {
            return Err(range_not_satisfiable(file_size));
        }
        ByteRange { start, end }
    };

    Ok(Some(range))
}

/// 构造 416 错误。
///
/// # 参数
/// - `file_size`：文件大小（用于 Content-Range 语义提示）
///
/// # 返回值
/// - `ApiError`：Range 不满足
fn range_not_satisfiable(file_size: u64) -> ApiError {
    ApiError {
        status: StatusCode::RANGE_NOT_SATISFIABLE,
        code: 1416,
        msg: format!("stream_range_unsatisfiable:{file_size}"),
        data: None,
    }
}

/// 根据扩展名推断 Content-Type。
///
/// # 参数
/// - `path`：音频文件路径
///
/// # 返回值
/// - `String`：MIME 类型
fn guess_content_type(path: &Path) -> String {
    mime_guess::from_path(path)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_string()
}

/// 打开文件并构造指定区间的流式 Body。
///
/// # 参数
/// - `path`：文件路径
/// - `start`：起始偏移
/// - `len`：读取长度
///
/// # 返回值
/// - `Ok(Body)`：流式响应体
/// - `Err(ApiError)`：IO 失败
async fn open_range_body(
    mut file: tokio::fs::File,
    start: u64,
    len: u64,
) -> Result<Body, ApiError> {
    file.seek(SeekFrom::Start(start))
        .await
        .map_err(|err| ApiError::internal(format!("stream_seek_failed:{err}")))?;
    let limited = file.take(len);
    let stream = ReaderStream::new(limited);
    Ok(Body::from_stream(stream))
}

/// 音频流查询参数。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct LibraryStreamQuery {
    /// 可选音质档位：`original`（原文件直出，默认）、`high`、`balanced`、`saver`。
    pub quality: Option<String>,
    /// 可选流式编码格式：`opus`（默认优先，极速流式）、`mp3`（全平台流式回退）、`m4a`（传统兼容）。
    pub format: Option<String>,
    /// 可选起播时间偏移（秒，非负有限浮点数）；用于实时流尚未落盘前的快速 Seek。
    pub offset: Option<f64>,
    /// 可选曲目版本指纹（源音频 `file_mtime` 秒数）；匹配当前源文件时放宽浏览器原生缓存有效期。
    pub v: Option<String>,
}

/// 后台预热查询参数。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct PrewarmStreamQuery {
    /// 目标音质档位（默认 `balanced`）。
    pub quality: Option<String>,
    /// 偏好流式编码格式（`opus` / `mp3` / `m4a`，缺省由服务端择优）。
    pub format: Option<String>,
}

/// 后台预热响应载荷。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PrewarmStreamResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 预热调度状态。
    pub status: PrewarmStatus,
    /// 生效音质档位。
    pub quality: StreamQuality,
    /// 生效转码格式（直通/跳过时为 `null`）。
    pub format: Option<StreamFormat>,
}

/// 校验并提取歌曲安全源路径与文件元信息（供流式播放与预热接口共用）。
struct LoadedSongSource {
    path: PathBuf,
    file: tokio::fs::File,
    size: u64,
    mtime: u64,
    format: Option<String>,
    bitrate: Option<u32>,
    sample_rate: Option<u32>,
}

async fn load_song_source(state: &AppState, song_id: i64) -> Result<LoadedSongSource, ApiError> {
    let repo = LibraryRepository::new(state.settings.clone());
    let record = repo
        .track_content(song_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found(format!("song_not_found:{song_id}")))?;

    let source_path_raw = record.path.clone();
    let (path, source_file) = tokio::task::spawn_blocking(move || {
        let path = resolve_safe_audio_path(&source_path_raw)?;
        let file = crate::domain::library::assets::safe_file(&path).map_err(|_| ApiError {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg: "stream_path_forbidden".into(),
            data: None,
        })?;
        Ok::<_, ApiError>((path, file))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))??;

    let file = tokio::fs::File::from_std(source_file);
    let meta = file
        .metadata()
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let size = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or_default();

    Ok(LoadedSongSource {
        path,
        file,
        size,
        mtime,
        format: record.format,
        bitrate: record.bitrate,
        sample_rate: record.sample_rate,
    })
}

/// 校验可选起播偏移秒数。
fn parse_optional_offset(raw: Option<f64>) -> Result<Option<f64>, ApiError> {
    let Some(secs) = raw else {
        return Ok(None);
    };
    if !secs.is_finite() || secs < 0.0 {
        return Err(ApiError::invalid_request("invalid_stream_offset"));
    }
    if secs <= 0.0 {
        return Ok(None);
    }
    Ok(Some(secs))
}

/// 完整静态/已缓存音频流的浏览器长期缓存头（带匹配版本指纹 `v` 时启用，7 天有效）。
const STATIC_STREAM_VERSIONED_CACHE_CONTROL: &str = "private, max-age=604800, no-transform";
/// 未携带版本指纹或指纹过期时的协商缓存头，避免旧 URL 污染浏览器磁盘缓存。
const STATIC_STREAM_UNVERSIONED_CACHE_CONTROL: &str = "private, max-age=0, no-transform";

/// 根据请求携带的版本指纹 `v` 与当前源音频 `mtime` 计算完整音频流的 `Cache-Control` 策略。
///
/// 仅当 `v` 非空且与当前源音频 `mtime` 一致时放宽为 7 天私有缓存，使浏览器原生 HTTP
/// 磁盘缓存可直接复用 `206 Partial Content` 分片并在重播/单曲循环时省下重复流量；
/// 若未传 `v` 或 `v` 已过期（例如音频文件更新但前端持有旧快照），退回 `max-age=0`。
///
/// # 参数
/// - `version_token`：查询参数 `v`
/// - `source_mtime`：当前源音频文件修改时间戳（秒）
///
/// # 返回值
/// - `&'static str`：响应 `Cache-Control` 头值
fn resolve_static_stream_cache_control(
    version_token: Option<&str>,
    source_mtime: u64,
) -> &'static str {
    let Some(token) = version_token.map(str::trim).filter(|s| !s.is_empty()) else {
        return STATIC_STREAM_UNVERSIONED_CACHE_CONTROL;
    };
    if source_mtime > 0 && token == source_mtime.to_string() {
        STATIC_STREAM_VERSIONED_CACHE_CONTROL
    } else {
        STATIC_STREAM_UNVERSIONED_CACHE_CONTROL
    }
}

/// 格式化 `Server-Timing` 观测头。
fn build_server_timing(db_ms: f64, resolve_ms: f64, total_ms: f64) -> String {
    format!("db;dur={db_ms:.1}, resolve;dur={resolve_ms:.1}, total;dur={total_ms:.1}")
}

/// 允许浏览器跨源读取的流式响应头清单。
const STREAM_EXPOSE_HEADERS: &str = "Accept-Ranges, Content-Range, Content-Length, ETag, Server-Timing, X-Melo-Stream-Quality, X-Melo-Stream-Mode, X-Melo-Stream-Format, X-Melo-Stream-Offset";

/// 流式返回歌曲音频，支持按需流式转码（`?quality=&format=&offset=`）、`ETag`/`304` 与 HTTP `Range`。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
/// - `query`：音质档位、编码格式与可选偏移秒数参数
/// - `method`：HTTP 方法（支持 `GET` / `HEAD`）
/// - `headers`：请求头（读取 `Range` / `If-None-Match`）
///
/// # 返回值
/// - `Ok(Response)`：200/206/304 音频流
/// - `Err(ApiError)`：不存在、路径非法、参数无效或 Range 非法
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/stream",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    params(
        ("id" = i64, Path, description = "歌曲 ID"),
        LibraryStreamQuery
    ),
    responses(
        (status = 200, description = "完整音频流或实时流式转码响应"),
        (status = 206, description = "Range 局部音频流"),
        (status = 304, description = "音频流未变更（ETag 命中）"),
        (status = 400, description = "音质档位、格式或偏移参数无效"),
        (status = 403, description = "路径穿越被拒绝"),
        (status = 404, description = "歌曲或文件不存在"),
        (status = 416, description = "Range 无法满足")
    )
)]
pub async fn stream_song(
    State(state): State<AppState>,
    AxumPath(song_id): AxumPath<i64>,
    Query(query): Query<LibraryStreamQuery>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let started = Instant::now();
    let requested_quality = StreamQuality::parse_optional(query.quality.as_deref())
        .map_err(ApiError::invalid_request)?;
    let requested_format =
        StreamFormat::parse_optional(query.format.as_deref()).map_err(ApiError::invalid_request)?;
    let offset_seconds = parse_optional_offset(query.offset)?;

    let source = load_song_source(&state, song_id).await?;
    // 播放开始时非阻塞尝试原地提权插队（未开启自动刮削的目录会在 <1ms 内严格跳过）。
    if method != Method::HEAD && offset_seconds.is_none() {
        let urgent_state = state.clone();
        tokio::spawn(async move {
            let _ = crate::daemon::auto_scrape::enqueue_urgent_on_play_if_eligible(
                &urgent_state,
                song_id,
            )
            .await;
        });
    }
    let db_ms = started.elapsed().as_secs_f64() * 1000.0;

    let resolve_started = Instant::now();
    let resolution = state
        .transcoder
        .resolve_stream(TranscodeRequest {
            song_id,
            source_path: &source.path,
            file_size: source.size,
            file_mtime: source.mtime,
            source_format: source.format.as_deref(),
            source_bitrate_kbps: source.bitrate,
            source_sample_rate: source.sample_rate,
            quality: requested_quality,
            format: requested_format,
            offset_seconds,
            head_only: method == Method::HEAD,
        })
        .await
        .map_err(ApiError::from)?;
    let resolve_ms = resolve_started.elapsed().as_secs_f64() * 1000.0;
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let server_timing = build_server_timing(db_ms, resolve_ms, total_ms);

    // 实时流（边转边推或 offset Seek）与 HEAD 占位分支：未知总字节长度，以 chunked 200 OK 极速首包返回。
    match resolution {
        StreamResolution::LiveStream {
            stream,
            format,
            mode,
            quality,
            offset_seconds: effective_offset,
        } => {
            drop(source.file);
            let mut response = Response::builder()
                .status(StatusCode::OK)
                .header(header::ACCEPT_RANGES, "none")
                .header(header::CONTENT_TYPE, format.content_type())
                .header(header::CACHE_CONTROL, "private, no-store, no-transform")
                .header("server-timing", server_timing)
                .header("x-melo-stream-quality", quality.as_str())
                .header("x-melo-stream-mode", mode.as_str())
                .header("x-melo-stream-format", format.as_str());
            if let Some(secs) = effective_offset {
                response = response.header("x-melo-stream-offset", format!("{secs:.3}"));
            }
            if let Ok(value) = HeaderValue::from_str(STREAM_EXPOSE_HEADERS) {
                response = response.header(header::ACCESS_CONTROL_EXPOSE_HEADERS, value);
            }
            response
                .body(Body::from_stream(stream))
                .map_err(|err| ApiError::internal(format!("stream_live_build_failed:{err}")))
        }
        StreamResolution::LiveHead {
            format,
            mode,
            quality,
        } => {
            drop(source.file);
            let mut response = Response::builder()
                .status(StatusCode::OK)
                .header(header::ACCEPT_RANGES, "none")
                .header(header::CONTENT_TYPE, format.content_type())
                .header(header::CACHE_CONTROL, "private, no-store, no-transform")
                .header("server-timing", server_timing)
                .header("x-melo-stream-quality", quality.as_str())
                .header("x-melo-stream-mode", mode.as_str())
                .header("x-melo-stream-format", format.as_str());
            if let Ok(value) = HeaderValue::from_str(STREAM_EXPOSE_HEADERS) {
                response = response.header(header::ACCESS_CONTROL_EXPOSE_HEADERS, value);
            }
            response
                .body(Body::empty())
                .map_err(|err| ApiError::internal(format!("stream_live_head_failed:{err}")))
        }
        other => {
            let (
                file,
                file_size,
                content_type,
                etag,
                delivery_mode,
                effective_quality,
                effective_format,
            ) = match other {
                StreamResolution::Original { mode } => (
                    source.file,
                    source.size,
                    guess_content_type(&source.path),
                    format!("\"{song_id}-{}-{}-original\"", source.size, source.mtime),
                    mode,
                    StreamQuality::Original,
                    "original",
                ),
                StreamResolution::Transcoded {
                    cache_path,
                    format,
                    mode,
                    quality,
                } => {
                    drop(source.file);
                    let cache_file = tokio::fs::File::open(&cache_path).await.map_err(|err| {
                        ApiError::internal(format!("stream_cache_open_failed:{err}"))
                    })?;
                    let cache_size = cache_file
                        .metadata()
                        .await
                        .map_err(|err| {
                            ApiError::internal(format!("stream_cache_meta_failed:{err}"))
                        })?
                        .len();
                    (
                        cache_file,
                        cache_size,
                        format.content_type().to_string(),
                        format!(
                            "\"{song_id}-{}-{}-{}-{}-{cache_size}\"",
                            source.size,
                            source.mtime,
                            quality.as_str(),
                            format.as_str()
                        ),
                        mode,
                        quality,
                        format.as_str(),
                    )
                }
                StreamResolution::LiveStream { .. } | StreamResolution::LiveHead { .. } => {
                    unreachable!("live variants handled above")
                }
            };

            let cache_control =
                resolve_static_stream_cache_control(query.v.as_deref(), source.mtime);
            if headers.get(header::RANGE).is_none()
                && headers
                    .get(header::IF_NONE_MATCH)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|inm| {
                        inm.split(',')
                            .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
                    })
            {
                return Response::builder()
                    .status(StatusCode::NOT_MODIFIED)
                    .header(header::ETAG, etag)
                    .header(header::CACHE_CONTROL, cache_control)
                    .header("server-timing", server_timing)
                    .header("x-melo-stream-quality", effective_quality.as_str())
                    .header("x-melo-stream-mode", delivery_mode.as_str())
                    .header("x-melo-stream-format", effective_format)
                    .body(Body::empty())
                    .map_err(|err| ApiError::internal(format!("stream_304_build_failed:{err}")));
            }

            let range = match parse_byte_range(&headers, file_size) {
                Ok(range) => range,
                Err(err) if err.status == StatusCode::RANGE_NOT_SATISFIABLE => {
                    // RFC 9110: 416 响应应携带 `Content-Range: bytes */<size>`，供 iOS Safari 等播放器恢复探测。
                    return Response::builder()
                        .status(StatusCode::RANGE_NOT_SATISFIABLE)
                        .header(header::ACCEPT_RANGES, "bytes")
                        .header(header::CONTENT_RANGE, format!("bytes */{file_size}"))
                        .body(Body::empty())
                        .map_err(|e| ApiError::internal(format!("stream_416_build_failed:{e}")));
                }
                Err(err) => return Err(err),
            };

            let (status, start, end) = match range {
                None => {
                    if file_size == 0 {
                        (StatusCode::OK, 0, 0)
                    } else {
                        (StatusCode::OK, 0, file_size - 1)
                    }
                }
                Some(r) => (StatusCode::PARTIAL_CONTENT, r.start, r.end),
            };

            let len = if file_size == 0 {
                0
            } else {
                end.saturating_sub(start).saturating_add(1)
            };
            let body = if method == Method::HEAD {
                Body::empty()
            } else {
                open_range_body(file, start, len).await?
            };

            let mut response = Response::builder()
                .status(status)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_TYPE, content_type)
                .header(header::CONTENT_LENGTH, len.to_string())
                .header(header::ETAG, etag)
                // no-transform 禁止反代对二进制音频流二次压缩或改写分片边界
                .header(header::CACHE_CONTROL, cache_control)
                .header("server-timing", server_timing)
                .header("x-melo-stream-quality", effective_quality.as_str())
                .header("x-melo-stream-mode", delivery_mode.as_str())
                .header("x-melo-stream-format", effective_format);

            if status == StatusCode::PARTIAL_CONTENT {
                let content_range = format!("bytes {start}-{end}/{file_size}");
                response = response.header(header::CONTENT_RANGE, content_range);
            }

            if let Ok(value) = HeaderValue::from_str(STREAM_EXPOSE_HEADERS) {
                response = response.header(header::ACCESS_CONTROL_EXPOSE_HEADERS, value);
            }

            response
                .body(body)
                .map_err(|err| ApiError::internal(format!("stream_response_build_failed:{err}")))
        }
    }
}

/// 后台低优先级预热指定歌曲的按需转码缓存（供前端预热下一首实现切歌秒开）。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：待预热的歌曲 ID
/// - `query`：目标音质与偏好格式
///
/// # 返回值
/// - `Ok((StatusCode, Json<ApiResponse<PrewarmStreamResponse>>))`：200（已就绪/直通/跳过）或 202（已排入/进行中）
/// - `Err(ApiError)`：参数非法、路径非法或歌曲不存在
#[utoipa::path(
    post,
    path = "/api/library/songs/{id}/stream/prewarm",
    security(("bearerAuth"=[]),("sessionCookie"=[])),
    params(
        ("id" = i64, Path, description = "歌曲 ID"),
        PrewarmStreamQuery
    ),
    responses(
        (status = 200, description = "缓存已就绪、直通无需预热或繁忙跳过", body = crate::api::response::ApiResponse<PrewarmStreamResponse>),
        (status = 202, description = "已排入后台低优先级转码预热", body = crate::api::response::ApiResponse<PrewarmStreamResponse>),
        (status = 400, description = "音质档位或格式参数无效"),
        (status = 404, description = "歌曲或文件不存在")
    )
)]
pub async fn prewarm_song_stream(
    State(state): State<AppState>,
    AxumPath(song_id): AxumPath<i64>,
    Query(query): Query<PrewarmStreamQuery>,
) -> Result<(StatusCode, Json<ApiResponse<PrewarmStreamResponse>>), ApiError> {
    let quality = match query.quality.as_deref() {
        Some(raw) => StreamQuality::parse_optional(Some(raw)).map_err(ApiError::invalid_request)?,
        None => StreamQuality::Balanced,
    };
    let format =
        StreamFormat::parse_optional(query.format.as_deref()).map_err(ApiError::invalid_request)?;

    let source = load_song_source(&state, song_id).await?;
    drop(source.file);

    let (status, effective_quality, effective_format) = state
        .transcoder
        .prewarm_stream(TranscodeRequest {
            song_id,
            source_path: &source.path,
            file_size: source.size,
            file_mtime: source.mtime,
            source_format: source.format.as_deref(),
            source_bitrate_kbps: source.bitrate,
            source_sample_rate: source.sample_rate,
            quality,
            format,
            offset_seconds: None,
            head_only: false,
        })
        .await
        .map_err(ApiError::from)?;

    let http_status = match status {
        PrewarmStatus::Queued | PrewarmStatus::InFlight => StatusCode::ACCEPTED,
        PrewarmStatus::Ready | PrewarmStatus::Passthrough | PrewarmStatus::Skipped => {
            StatusCode::OK
        }
    };

    Ok((
        http_status,
        Json(ApiResponse::ok(PrewarmStreamResponse {
            song_id,
            status,
            quality: effective_quality,
            format: effective_format,
        })),
    ))
}
