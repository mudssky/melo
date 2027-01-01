use std::path::{Component, Path, PathBuf};

use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::download::ensure_default_download_root;
use crate::domain::events::LibraryEvent;

/// 单次音频文件上传体积上限（256 MiB，兼容 Hi-Res FLAC / WAV 无损母带）。
pub const MAX_LIBRARY_UPLOAD_BYTES: usize = 256 * 1024 * 1024;

/// 允许上传至服务端曲库的音频扩展名白名单（全小写）。
pub const ALLOWED_UPLOAD_AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "m4a", "aac", "ogg", "opus", "wav", "aiff", "aif", "alac", "wma", "ape", "wv",
];

/// 上传音频文件至服务端曲库时的查询参数（音频原始字节直接置于 HTTP Body，避免 Base64 膨胀）。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct UploadLibraryAudioQuery {
    /// 原始音频文件名（必须含受支持音频扩展名，禁止路径分隔符与目录穿越）。
    pub filename: String,
}

/// 服务端接收音频文件上传并即时索引入库后的响应体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UploadLibraryAudioResponse {
    /// 入库后的曲目 ID。
    pub song_id: i64,
    /// 服务端最终落盘绝对路径。
    pub path: String,
    /// 最终落盘文件名（发生同名不同内容冲突时自动追加 `(2)` 等序号）。
    pub filename: String,
    /// 写入（或复用）的音频文件字节数。
    pub size_bytes: u64,
    /// 若目标目录已存在同字节数且内容 SHA-256 相同的同名文件，返回 `true` 并复用既有文件。
    pub already_existed: bool,
}

/// 校验并规范化上传音频文件名（防路径穿越、拒绝隐藏文件、强校验音频扩展名白名单）。
///
/// # 参数
/// - `raw`：客户端传入的原始文件名
///
/// # 返回值
/// - `Result<(String, String, String), ApiError>`：通过时返回 `(规范文件名, 主干名, 小写扩展名)`
pub fn sanitize_upload_filename(raw: &str) -> Result<(String, String, String), ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::invalid_request("invalid_upload_filename:empty"));
    }
    if trimmed.len() > 240 {
        return Err(ApiError::invalid_request(
            "invalid_upload_filename:too_long",
        ));
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.contains("..")
        || trimmed.starts_with('.')
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return Err(ApiError::invalid_request(
            "invalid_upload_filename:unsafe_characters",
        ));
    }

    let path = Path::new(trimmed);
    let mut components = path.components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => {}
        _ => {
            return Err(ApiError::invalid_request(
                "invalid_upload_filename:path_traversal",
            ));
        }
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::invalid_request("unsupported_audio_extension:missing"))?;

    if !ALLOWED_UPLOAD_AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        return Err(ApiError::invalid_request(format!(
            "unsupported_audio_extension:{ext}"
        )));
    }

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::invalid_request("invalid_upload_filename:empty_stem"))?;

    Ok((trimmed.to_string(), stem.to_string(), ext))
}

/// 校验目标落盘路径，支持同名同内容幂等复用与冲突自动编号 `name (2).ext`。
///
/// # 参数
/// - `target_dir`：目标曲库根目录
/// - `filename`：规范化后的原始文件名
/// - `stem`：文件名主干
/// - `ext`：小写音频扩展名
/// - `incoming_bytes`：待写入的音频字节切片
///
/// # 返回值
/// - `Result<(PathBuf, String, bool), ApiError>`：`(最终落盘路径, 最终文件名, 是否已存在同内容文件)`
pub fn resolve_collision_safe_destination(
    target_dir: &Path,
    filename: &str,
    stem: &str,
    ext: &str,
    incoming_bytes: &[u8],
) -> Result<(PathBuf, String, bool), ApiError> {
    let incoming_len = incoming_bytes.len() as u64;
    let incoming_hash = sha256_bytes(incoming_bytes);

    let first_candidate = target_dir.join(filename);
    if !first_candidate.exists() {
        return Ok((first_candidate, filename.to_string(), false));
    }
    if is_same_file_content(&first_candidate, incoming_len, &incoming_hash) {
        return Ok((first_candidate, filename.to_string(), true));
    }

    for idx in 2..=9999u32 {
        let candidate_name = format!("{stem} ({idx}).{ext}");
        let candidate_path = target_dir.join(&candidate_name);
        if !candidate_path.exists() {
            return Ok((candidate_path, candidate_name, false));
        }
        if is_same_file_content(&candidate_path, incoming_len, &incoming_hash) {
            return Ok((candidate_path, candidate_name, true));
        }
    }

    Err(ApiError::internal(
        "upload_filename_collision_exhausted".to_string(),
    ))
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

fn is_same_file_content(path: &Path, expected_len: u64, expected_hash: &[u8; 32]) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != expected_len {
        return false;
    }
    let Ok(existing_bytes) = std::fs::read(path) else {
        return false;
    };
    sha256_bytes(&existing_bytes) == *expected_hash
}

/// 解析音频上传目标目录：优先选用首个已启用且可写的曲库根目录，否则自动回退至默认下载收歌目录并登记为曲库根。
async fn resolve_upload_target_dir(state: &AppState) -> Result<PathBuf, ApiError> {
    let roots = state.library.repository().list_library_roots().await?;
    if let Some(root) = roots.into_iter().find(|r| r.enabled && !r.read_only) {
        let dir = PathBuf::from(&root.path);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|err| ApiError::internal(format!("upload_target_dir_create_failed: {err}")))?;
        return Ok(dir);
    }

    let fallback_root = ensure_default_download_root(state).await?;
    Ok(PathBuf::from(fallback_root.path))
}

/// 接收客户端直传的原始音频二进制流，原子落盘至服务端可写曲库根目录并立即索引入库。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：包含 `filename` 的查询参数
/// - `bytes`：音频原始二进制数据（上限 256 MiB）
///
/// # 返回值
/// - `Result<Json<ApiResponse<UploadLibraryAudioResponse>>, ApiError>`：入库后的曲目 ID、落盘路径与体积
#[utoipa::path(
    post,
    path = "/api/library/upload",
    operation_id = "library_upload_audio",
    params(UploadLibraryAudioQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "音频文件原始二进制流（最大 256 MiB）"),
    responses(
        (status = 200, description = "音频文件上传并即时索引入库成功", body = crate::api::response::ApiResponse<UploadLibraryAudioResponse>),
        (status = 400, description = "文件名非法、扩展名不受支持、空文件或超过大小上限"),
        (status = 401, description = "未提供有效鉴权凭据")
    ),
    security(("bearerAuth" = []), ("sessionCookie" = []))
)]
pub async fn upload_audio(
    State(state): State<AppState>,
    Query(query): Query<UploadLibraryAudioQuery>,
    bytes: Bytes,
) -> Result<Json<ApiResponse<UploadLibraryAudioResponse>>, ApiError> {
    let (clean_name, stem, ext) = sanitize_upload_filename(&query.filename)?;
    if bytes.is_empty() {
        return Err(ApiError::invalid_request("empty_upload_body"));
    }
    if bytes.len() > MAX_LIBRARY_UPLOAD_BYTES {
        return Err(ApiError::invalid_request("upload_body_too_large"));
    }

    let target_dir = resolve_upload_target_dir(&state).await?;
    let payload_bytes = bytes;
    let target_dir_clone = target_dir.clone();
    let clean_name_clone = clean_name.clone();
    let stem_clone = stem.clone();
    let ext_clone = ext.clone();

    // 在阻塞池执行碰撞检测与原子写盘（使用 `.melo-import-` 暂存前缀避免后台扫描器读到半成品）
    let (dest_path, final_name, size_bytes, already_existed) =
        tokio::task::spawn_blocking(move || -> Result<(PathBuf, String, u64, bool), ApiError> {
            let (dest, final_filename, existed) = resolve_collision_safe_destination(
                &target_dir_clone,
                &clean_name_clone,
                &stem_clone,
                &ext_clone,
                &payload_bytes,
            )?;
            let size = payload_bytes.len() as u64;
            if !existed {
                let staging =
                    target_dir_clone.join(format!(".melo-import-upload-{}.tmp", Uuid::new_v4()));
                if let Err(err) = std::fs::write(&staging, &payload_bytes) {
                    let _ = std::fs::remove_file(&staging);
                    return Err(ApiError::internal(format!("upload_write_failed: {err}")));
                }
                if let Err(err) = std::fs::rename(&staging, &dest) {
                    let _ = std::fs::remove_file(&staging);
                    return Err(ApiError::internal(format!("upload_commit_failed: {err}")));
                }
            }
            Ok((dest, final_filename, size, existed))
        })
        .await
        .map_err(|err| ApiError::internal(format!("upload_io_join_failed: {err}")))??;

    // 立即索引该文件，使上传后的曲目无需等待全库扫描即可立即可见可播
    let song_id = state.library.ensure_song_id_for_path(&dest_path).await?;
    state
        .library
        .emit_event(LibraryEvent::SongUpdated { song_id });

    Ok(Json(ApiResponse::ok(UploadLibraryAudioResponse {
        song_id,
        path: dest_path.to_string_lossy().into_owned(),
        filename: final_name,
        size_bytes,
        already_existed,
    })))
}

#[cfg(test)]
mod tests;
