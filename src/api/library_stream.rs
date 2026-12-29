use std::io::SeekFrom;
use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::api::error::ApiError;
use crate::daemon::app::AppState;
use crate::domain::library::repository::LibraryRepository;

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
        return Err(ApiError {
            status: StatusCode::NOT_FOUND,
            code: 1404,
            msg: "stream_file_missing".into(),
            data: None,
        });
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

/// 流式返回歌曲音频，支持 HTTP Range。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
/// - `headers`：请求头（读取 Range）
///
/// # 返回值
/// - `Ok(Response)`：200/206 音频流
/// - `Err(ApiError)`：不存在、路径非法、Range 非法
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/stream",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    params(
        ("id" = i64, Path, description = "歌曲 ID")
    ),
    responses(
        (status = 200, description = "完整音频流"),
        (status = 206, description = "Range 局部音频流"),
        (status = 403, description = "路径穿越被拒绝"),
        (status = 404, description = "歌曲或文件不存在"),
        (status = 416, description = "Range 无法满足")
    )
)]
pub async fn stream_song(
    State(state): State<AppState>,
    AxumPath(song_id): AxumPath<i64>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    // future: transcode hook — e.g. honor `?max_bitrate=` once a StreamTranscode
    // backend exists. Unknown query keys are ignored today (forward-compatible).
    // Range: clients (HTMLAudio / iOS Safari) may send `HEAD` or `Range: bytes=0-1` for
    // probing and seek; we answer 206 + Accept-Ranges: bytes + Content-Range + no-transform.
    let repo = LibraryRepository::new(state.settings.clone());
    let record = repo
        .track_content(song_id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError {
            status: StatusCode::NOT_FOUND,
            code: 1404,
            msg: format!("song_not_found:{song_id}"),
            data: None,
        })?;

    let (path, file) = tokio::task::spawn_blocking(move || {
        let path = resolve_safe_audio_path(&record.path)?;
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
    let file = tokio::fs::File::from_std(file);
    let metadata = file
        .metadata()
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let file_size = metadata.len();
    let mtime_secs = metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let etag = format!("\"{song_id}-{file_size}-{mtime_secs}\"");
    let content_type = guess_content_type(&path);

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
        .header(header::CACHE_CONTROL, "private, max-age=0, no-transform");

    if status == StatusCode::PARTIAL_CONTENT {
        let content_range = format!("bytes {start}-{end}/{file_size}");
        response = response.header(header::CONTENT_RANGE, content_range);
    }

    // 允许 audio 元素跨源读取时的基础暴露（同源/代理场景下无害）
    if let Ok(value) = HeaderValue::from_str("Accept-Ranges, Content-Range, Content-Length, ETag") {
        response = response.header(header::ACCESS_CONTROL_EXPOSE_HEADERS, value);
    }

    response
        .body(body)
        .map_err(|err| ApiError::internal(format!("stream_response_build_failed:{err}")))
}
