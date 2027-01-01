//! 远端模式拖放音频文件与目录直传服务端曲库：
//! - 递归展开拖放目录（自动跳过隐藏文件/目录、非音频文件与符号链接循环）；
//! - 以分块流方式上传至 `{base_url}/api/library/upload?filename=...`（携带可选 Bearer 鉴权，零整文件内存峰值）；
//! - 汇总成功数、跳过数、失败数、入库曲目 ID 列表与错误摘要。

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

/// 支持上传至远端曲库的音频文件扩展名白名单（与服务端 `ALLOWED_UPLOAD_AUDIO_EXTENSIONS` 对齐）。
pub const SUPPORTED_UPLOAD_AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "m4a", "aac", "ogg", "opus", "wav", "aiff", "aif", "alac", "wma", "ape", "wv",
];

/// 单次批量上传最多保留的错误明细条数，避免异常目录拖放造成超大 IPC 载荷。
const MAX_REPORTED_ERRORS: usize = 20;

/// 远端拖放批量上传结果汇总 DTO。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RemoteUploadSummary {
    /// 成功上传并入库的音频文件数。
    pub uploaded_count: u32,
    /// 跳过的非音频、隐藏或不可访问条目数。
    pub skipped_count: u32,
    /// 上传失败的文件数。
    pub failed_count: u32,
    /// 成功入库的曲目 ID 列表。
    #[specta(type = Vec<specta_typescript::Number>)]
    pub uploaded_song_ids: Vec<i64>,
    /// 失败原因摘要（最多保留前 20 条）。
    pub errors: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct UploadApiEnvelope {
    code: i32,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    data: Option<UploadApiData>,
}

#[derive(Debug, Deserialize)]
struct UploadApiData {
    song_id: i64,
}

/// 判断给定路径是否具有受支持的音频扩展名（大小写不敏感）。
///
/// # 参数
/// - `path`：待检测文件路径
///
/// # 返回值
/// - `bool`：命中受支持音频扩展名返回 `true`
pub fn is_supported_upload_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.trim().to_ascii_lowercase())
        .is_some_and(|ext| SUPPORTED_UPLOAD_AUDIO_EXTENSIONS.contains(&ext.as_str()))
}

fn is_hidden_entry(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

/// 递归收集拖放路径列表中的所有可上传音频文件（过滤隐藏条目与非音频文件并去重）。
///
/// # 参数
/// - `raw_paths`：桌面拖放事件提供的文件或目录绝对路径列表
///
/// # 返回值
/// - `(Vec<PathBuf>, u32)`：`(按序去重后的可上传音频文件列表, 跳过的条目计数)`
pub fn collect_uploadable_audio_files(raw_paths: &[String]) -> (Vec<PathBuf>, u32) {
    let mut files = Vec::new();
    let mut seen_files = BTreeSet::new();
    let mut visited_dirs = BTreeSet::new();
    let mut skipped_count: u32 = 0;

    for raw in raw_paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        collect_path_recursive(
            &path,
            true,
            &mut files,
            &mut seen_files,
            &mut visited_dirs,
            &mut skipped_count,
        );
    }

    (files, skipped_count)
}

fn collect_path_recursive(
    path: &Path,
    is_root: bool,
    out: &mut Vec<PathBuf>,
    seen_files: &mut BTreeSet<PathBuf>,
    visited_dirs: &mut BTreeSet<PathBuf>,
    skipped_count: &mut u32,
) {
    if !is_root && is_hidden_entry(path) {
        *skipped_count = skipped_count.saturating_add(1);
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        *skipped_count = skipped_count.saturating_add(1);
        return;
    };
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        // 顶层显式拖入符号链接文件允许跟随，目录内符号链接直接跳过以防循环引用
        if !is_root {
            *skipped_count = skipped_count.saturating_add(1);
            return;
        }
    }

    if path.is_dir() {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !visited_dirs.insert(canonical) {
            return;
        }
        let Ok(read_dir) = std::fs::read_dir(path) else {
            *skipped_count = skipped_count.saturating_add(1);
            return;
        };
        let mut children: Vec<PathBuf> = read_dir
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .collect();
        children.sort();
        for child in children {
            collect_path_recursive(&child, false, out, seen_files, visited_dirs, skipped_count);
        }
        return;
    }

    if path.is_file() {
        if is_hidden_entry(path) || !is_supported_upload_audio_path(path) {
            *skipped_count = skipped_count.saturating_add(1);
            return;
        }
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if seen_files.insert(canonical) {
            out.push(path.to_path_buf());
        }
    } else {
        *skipped_count = skipped_count.saturating_add(1);
    }
}

/// 将单个本地文件封装为 64 KiB 分块流式 `reqwest::Body`（不整文件读入内存）。
fn build_streaming_file_body(path: PathBuf) -> Result<(reqwest::Body, u64), String> {
    let file = std::fs::File::open(&path)
        .map_err(|err| format!("无法打开文件 {}: {err}", path.display()))?;
    let size = file
        .metadata()
        .map_err(|err| format!("读取文件大小失败 {}: {err}", path.display()))?
        .len();
    let stream = futures_util::stream::try_unfold(file, |mut f| async move {
        let (f, chunk) = tauri::async_runtime::spawn_blocking(move || {
            let mut buf = vec![0u8; 64 * 1024];
            match f.read(&mut buf) {
                Ok(0) => Ok((f, None)),
                Ok(n) => {
                    buf.truncate(n);
                    Ok((f, Some(buf)))
                }
                Err(err) => Err(err),
            }
        })
        .await
        .map_err(|err| std::io::Error::other(format!("file read join error: {err}")))??;
        Ok::<Option<(Vec<u8>, std::fs::File)>, std::io::Error>(chunk.map(|bytes| (bytes, f)))
    });
    Ok((reqwest::Body::wrap_stream(stream), size))
}

/// 对查询参数中的文件名执行 RFC 3986 百分号编码（兼容中文、空格与保留符号）。
///
/// # 参数
/// - `input`：待编码原始文本
///
/// # 返回值
/// - `String`：安全的 URL Query 编码值
pub fn percent_encode_query_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(char::from(byte));
        } else {
            out.push('%');
            let hi = (byte >> 4) & 0x0F;
            let lo = byte & 0x0F;
            out.push(char::from(if hi < 10 { b'0' + hi } else { b'A' + hi - 10 }));
            out.push(char::from(if lo < 10 { b'0' + lo } else { b'A' + lo - 10 }));
        }
    }
    out
}

/// 批量递归展开并将拖放的本地音频文件流式上传到远端 Melo 服务端 `/api/library/upload`。
///
/// # 参数
/// - `paths`：桌面拖放事件提供的文件或文件夹路径列表
/// - `base_url`：远端 Melo 服务端基础地址
/// - `token`：Bearer Token（免登服务传空字符串）
///
/// # 返回值
/// - `Result<RemoteUploadSummary, String>`：上传汇总结果（含成功/跳过/失败计数与曲目 ID）
pub async fn upload_files_to_remote(
    paths: Vec<String>,
    base_url: String,
    token: String,
) -> Result<RemoteUploadSummary, String> {
    let trimmed_base = base_url.trim().trim_end_matches('/').to_string();
    if trimmed_base.is_empty() {
        return Err("远端服务端地址为空，无法上传音频文件".to_string());
    }

    let (files, skipped_count) =
        tauri::async_runtime::spawn_blocking(move || collect_uploadable_audio_files(&paths))
            .await
            .map_err(|err| format!("展开拖放目录失败: {err}"))?;

    let mut summary = RemoteUploadSummary {
        skipped_count,
        ..RemoteUploadSummary::default()
    };

    if files.is_empty() {
        return Ok(summary);
    }

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|err| format!("初始化 HTTP 上传客户端失败: {err}"))?;

    let trimmed_token = token.trim().to_string();

    for file_path in files {
        let filename = match file_path.file_name().and_then(|n| n.to_str()) {
            Some(name) if !name.trim().is_empty() => name.trim().to_string(),
            _ => {
                summary.skipped_count = summary.skipped_count.saturating_add(1);
                continue;
            }
        };

        let (body, file_size) = match build_streaming_file_body(file_path.clone()) {
            Ok(pair) => pair,
            Err(err) => {
                summary.failed_count = summary.failed_count.saturating_add(1);
                push_error(&mut summary.errors, format!("{filename}: {err}"));
                continue;
            }
        };

        let url = format!(
            "{trimmed_base}/api/library/upload?filename={}",
            percent_encode_query_value(&filename)
        );
        let mut req = client
            .post(&url)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .header(reqwest::header::CONTENT_LENGTH, file_size)
            .body(body);
        if !trimmed_token.is_empty() {
            req = req.bearer_auth(&trimmed_token);
        }

        match req.send().await {
            Ok(resp) => {
                let status = resp.status();
                let resp_text = resp.text().await.unwrap_or_default();
                if !status.is_success() {
                    summary.failed_count = summary.failed_count.saturating_add(1);
                    let detail = extract_server_error_message(&resp_text)
                        .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
                    push_error(&mut summary.errors, format!("{filename}: {detail}"));
                    continue;
                }
                match serde_json::from_str::<UploadApiEnvelope>(&resp_text) {
                    Ok(env) if env.code == 0 => {
                        if let Some(data) = env.data {
                            summary.uploaded_count = summary.uploaded_count.saturating_add(1);
                            summary.uploaded_song_ids.push(data.song_id);
                        } else {
                            summary.failed_count = summary.failed_count.saturating_add(1);
                            push_error(
                                &mut summary.errors,
                                format!("{filename}: 服务端响应缺少 data 字段"),
                            );
                        }
                    }
                    Ok(env) => {
                        summary.failed_count = summary.failed_count.saturating_add(1);
                        let msg = env
                            .message
                            .unwrap_or_else(|| format!("服务端返回错误码 {}", env.code));
                        push_error(&mut summary.errors, format!("{filename}: {msg}"));
                    }
                    Err(err) => {
                        summary.failed_count = summary.failed_count.saturating_add(1);
                        push_error(
                            &mut summary.errors,
                            format!("{filename}: 解析上传响应失败 ({err})"),
                        );
                    }
                }
            }
            Err(err) => {
                summary.failed_count = summary.failed_count.saturating_add(1);
                push_error(
                    &mut summary.errors,
                    format!("{filename}: 网络请求失败 ({err})"),
                );
            }
        }
    }

    Ok(summary)
}

fn push_error(errors: &mut Vec<String>, message: String) {
    if errors.len() < MAX_REPORTED_ERRORS {
        errors.push(message);
    }
}

fn extract_server_error_message(body: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(body).ok()?;
    parsed
        .get("message")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

#[cfg(test)]
mod tests;
