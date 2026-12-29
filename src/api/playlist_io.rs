use std::collections::HashSet;
use std::path::PathBuf;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::playlist::map_playlist_error;
use crate::api::response::ApiResponse;
use crate::api::system::{FsBrowseEntry, list_child_directories, validate_allowed_server_path};
use crate::daemon::app::AppState;
use crate::domain::playlist::codec::{ExportPathMode, PlaylistFileFormat};
use crate::domain::playlist::folder::FolderPlaylistSpec;
use crate::domain::playlist::import::{
    ImportMatchOptions, PlaylistImportPreviewResult, ServerPlaylistFileEntry,
    discover_playlist_files,
};
use crate::domain::playlist::service::{
    BatchPinFoldersResult, ImportCommitResult, ImportConflictStrategy,
};

/// 单个歌单文件读取体积上限（10 MiB），防止误选超大非文本文件。
const MAX_PLAYLIST_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// 固定曲库文件夹为动态歌单请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PinFolderPlaylistRequest {
    /// 曲库根目录 ID。
    pub root_id: i64,
    /// 相对根目录的 POSIX 目录路径（空字符串表示整个根目录）。
    #[serde(default)]
    pub relative_dir: String,
    /// 可选自定义歌单名（留空取目录名）。
    #[serde(default)]
    pub name: Option<String>,
    /// 是否递归包含子目录（默认 `true`）。
    #[serde(default = "default_true")]
    pub recursive: bool,
    /// 可选描述。
    #[serde(default)]
    pub description: Option<String>,
}

fn default_true() -> bool {
    true
}

/// 固定/更新文件夹歌单响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PinFolderPlaylistResponse {
    /// 歌单名。
    pub name: String,
    /// 歌单类型（固定 `folder`）。
    pub kind: String,
    /// 生效的目录规则。
    pub folder_spec: FolderPlaylistSpec,
}

/// 批量固定曲库一级子目录为文件夹歌单请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct BatchPinFoldersRequest {
    /// 曲库根目录 ID。
    pub root_id: i64,
    /// 需要排除的一级目录名列表（如 `["Others", "TrashSongs"]`）。
    #[serde(default)]
    pub exclude_dirs: Vec<String>,
    /// 是否递归包含子目录（默认 `true`）。
    #[serde(default = "default_true")]
    pub recursive: bool,
}

/// 更新已有文件夹动态歌单配置请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct UpdateFolderPlaylistRequest {
    /// 是否递归包含子目录。
    pub recursive: bool,
}

/// 将动态歌单另存为静态歌单快照请求。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct SnapshotPlaylistRequest {
    /// 目标静态歌单名（留空默认 `<原名> (快照)`）。
    #[serde(default)]
    pub name: Option<String>,
}

/// 静态歌单快照结果响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SnapshotPlaylistResponse {
    /// 新建静态歌单名。
    pub name: String,
    /// 复制进去的曲目数量。
    pub count: usize,
}

/// 浏览服务端目录内歌单文件的查询参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct ServerPlaylistBrowseQuery {
    /// 目标服务端目录绝对路径（留空返回白名单顶层或根目录）。
    pub path: Option<String>,
}

/// 服务端目录与可导入歌单文件浏览响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ServerPlaylistBrowseResponse {
    /// 当前目录路径（处于白名单虚拟顶层时为空串）。
    pub current_path: String,
    /// 上一级目录路径。
    pub parent_path: Option<String>,
    /// 当前生效的白名单根目录列表。
    pub allowed_roots: Vec<String>,
    /// 当前目录下的子目录列表。
    pub directories: Vec<FsBrowseEntry>,
    /// 当前目录下可直接导入的歌单文件列表（`.m3u` / `.m3u8` / `.pls` / `.xspf` / `.csv` / `.json`）。
    pub files: Vec<ServerPlaylistFileEntry>,
}

/// 歌单导入 Dry-Run 预览请求（支持上传文本或直接读取服务端路径二选一）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PlaylistImportPreviewRequest {
    /// 前端上传读取的歌单 UTF-8 文本内容（与 `server_path` 二选一）。
    #[serde(default)]
    pub content: Option<String>,
    /// 服务端歌单文件绝对路径（受 `browse_allowed_roots` 白名单约束，与 `content` 二选一）。
    #[serde(default)]
    pub server_path: Option<String>,
    /// 可选原始文件名（用于扩展名识别与默认歌单名推导）。
    #[serde(default)]
    pub file_name: Option<String>,
    /// 可选显式指定格式（缺省自动识别）。
    #[serde(default)]
    pub format: Option<PlaylistFileFormat>,
    /// 可选旧路径前缀（如 `D:\BaiduSyncdisk\MusicLibrary`）。
    #[serde(default)]
    pub path_prefix_from: Option<String>,
    /// 可选替换路径前缀。
    #[serde(default)]
    pub path_prefix_to: Option<String>,
}

/// 确认提交单个歌单导入请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct PlaylistImportCommitRequest {
    /// 目标歌单名。
    pub name: String,
    /// 可选歌单简介。
    #[serde(default)]
    pub description: Option<String>,
    /// Dry-Run 确认后的曲库歌曲 ID 列表。
    pub song_ids: Vec<i64>,
    /// 同名冲突策略（默认 `rename`）。
    #[serde(default)]
    pub conflict_strategy: ImportConflictStrategy,
}

/// 批量导入服务端目录下多个歌单文件请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct BatchImportServerDirRequest {
    /// 服务端目录绝对路径（受 `browse_allowed_roots` 白名单保护）。
    pub dir_path: String,
    /// 可选仅导入指定文件名集合（为空时导入该目录下全部受支持的歌单文件）。
    #[serde(default)]
    pub file_names: Vec<String>,
    /// 可选旧路径前缀。
    #[serde(default)]
    pub path_prefix_from: Option<String>,
    /// 可选替换路径前缀。
    #[serde(default)]
    pub path_prefix_to: Option<String>,
    /// 同名冲突策略（默认 `rename`）。
    #[serde(default)]
    pub conflict_strategy: ImportConflictStrategy,
}

/// 服务端目录批量导入单文件明细。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BatchImportFileResult {
    /// 源文件名。
    pub file_name: String,
    /// 目标歌单名。
    pub playlist_name: String,
    /// 原文件条目总数。
    pub total_entries: usize,
    /// 成功匹配曲目数。
    pub matched_count: usize,
    /// 歧义条目数。
    pub ambiguous_count: usize,
    /// 缺失条目数。
    pub missing_count: usize,
    /// 是否跳过。
    pub skipped: bool,
    /// 可选错误信息（单个文件损坏不中断整批导入）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 服务端目录批量导入响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BatchImportServerDirResponse {
    /// 逐文件导入结果。
    pub items: Vec<BatchImportFileResult>,
    /// 成功写入的歌单数。
    pub imported_playlists: usize,
    /// 成功写入的总曲目数。
    pub imported_songs: usize,
}

/// 歌单导出查询参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct PlaylistExportQuery {
    /// 导出格式：`m3u8` / `json` / `pls` / `xspf` / `csv`（默认 `m3u8`）。
    pub format: Option<String>,
    /// 路径策略：`relative`（默认）或 `absolute`。
    pub path_mode: Option<String>,
}

/// 读取受大小上限与白名单保护的服务端歌单文本文件。
fn read_server_playlist_text(path: &std::path::Path) -> Result<String, ApiError> {
    let meta = std::fs::metadata(path)
        .map_err(|_| ApiError::not_found(format!("playlist_file_not_found:{}", path.display())))?;
    if meta.len() > MAX_PLAYLIST_FILE_BYTES {
        return Err(ApiError::invalid_request("playlist_file_too_large"));
    }
    let bytes = std::fs::read(path)
        .map_err(|err| ApiError::internal(format!("read_playlist_file_failed:{err}")))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// 将 UTF-8 文件名按 RFC 5987 百分号编码，用于 `Content-Disposition: attachment; filename*=UTF-8''...`。
fn encode_rfc5987_filename(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for &b in input.as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
        if safe {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// 固定曲库文件夹为动态文件夹歌单。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：文件夹固定参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<PinFolderPlaylistResponse>>, ApiError>`：创建后的文件夹歌单摘要
#[utoipa::path(
    post,
    path = "/api/playlists/folder",
    request_body = PinFolderPlaylistRequest,
    responses(
        (status = 200, description = "文件夹已固定为动态歌单", body = crate::api::response::ApiResponse<PinFolderPlaylistResponse>),
        (status = 404, description = "曲库根目录不存在"),
        (status = 409, description = "歌单名冲突")
    )
)]
pub async fn pin_folder(
    State(state): State<AppState>,
    Json(request): Json<PinFolderPlaylistRequest>,
) -> Result<Json<ApiResponse<PinFolderPlaylistResponse>>, ApiError> {
    let (name, folder_spec) = state
        .playlists
        .pin_folder(
            request.root_id,
            &request.relative_dir,
            request.name.as_deref(),
            request.recursive,
            request.description.as_deref(),
        )
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(PinFolderPlaylistResponse {
        name,
        kind: "folder".to_string(),
        folder_spec,
    })))
}

/// 批量将曲库根目录的一级子目录固定为动态文件夹歌单。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：批量固定请求（支持排除如 `Others` / `TrashSongs`）
///
/// # 返回值
/// - `Result<Json<ApiResponse<BatchPinFoldersResult>>, ApiError>`：创建与跳过清单
#[utoipa::path(
    post,
    path = "/api/playlists/folder/batch",
    request_body = BatchPinFoldersRequest,
    responses(
        (status = 200, description = "批量固定完成", body = crate::api::response::ApiResponse<BatchPinFoldersResult>),
        (status = 404, description = "曲库根目录不存在")
    )
)]
pub async fn batch_pin_folders(
    State(state): State<AppState>,
    Json(request): Json<BatchPinFoldersRequest>,
) -> Result<Json<ApiResponse<BatchPinFoldersResult>>, ApiError> {
    let result = state
        .playlists
        .batch_pin_top_folders(request.root_id, &request.exclude_dirs, request.recursive)
        .await
        .map_err(map_playlist_error)?;
    Ok(Json(ApiResponse::ok(result)))
}

/// 切换已有文件夹动态歌单的递归包含开关。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：文件夹歌单名
/// - `request`：递归开关更新
///
/// # 返回值
/// - `Result<Json<ApiResponse<PinFolderPlaylistResponse>>, ApiError>`：更新后的文件夹歌单规则
#[utoipa::path(
    patch,
    path = "/api/playlists/{name}/folder",
    params(("name" = String, Path, description = "文件夹歌单名")),
    request_body = UpdateFolderPlaylistRequest,
    responses(
        (status = 200, description = "已更新文件夹歌单规则", body = crate::api::response::ApiResponse<PinFolderPlaylistResponse>),
        (status = 400, description = "目标歌单不是文件夹类型"),
        (status = 404, description = "歌单不存在")
    )
)]
pub async fn update_folder(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(request): Json<UpdateFolderPlaylistRequest>,
) -> Result<Json<ApiResponse<PinFolderPlaylistResponse>>, ApiError> {
    let folder_spec = state
        .playlists
        .update_folder_recursive(&name, request.recursive)
        .await
        .map_err(map_playlist_error)?;
    Ok(Json(ApiResponse::ok(PinFolderPlaylistResponse {
        name,
        kind: "folder".to_string(),
        folder_spec,
    })))
}

/// 将动态文件夹歌单或智能歌单另存为可自由编辑的静态歌单快照。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：源歌单名
/// - `request`：可选新静态歌单名
///
/// # 返回值
/// - `Result<Json<ApiResponse<SnapshotPlaylistResponse>>, ApiError>`：快照结果
#[utoipa::path(
    post,
    path = "/api/playlists/{name}/snapshot",
    params(("name" = String, Path, description = "源歌单名")),
    request_body = SnapshotPlaylistRequest,
    responses(
        (status = 200, description = "已生成静态歌单快照", body = crate::api::response::ApiResponse<SnapshotPlaylistResponse>),
        (status = 404, description = "源歌单不存在")
    )
)]
pub async fn snapshot(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(request): Json<SnapshotPlaylistRequest>,
) -> Result<Json<ApiResponse<SnapshotPlaylistResponse>>, ApiError> {
    let (created_name, count) = state
        .playlists
        .snapshot_to_static(&name, request.name.as_deref())
        .await
        .map_err(map_playlist_error)?;
    Ok(Json(ApiResponse::ok(SnapshotPlaylistResponse {
        name: created_name,
        count,
    })))
}

/// 浏览服务端白名单目录并列出子目录及可导入的歌单文件（`.m3u`/`.m3u8`/`.pls`/`.xspf`/`.csv`/`.json`）。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：目标服务端目录路径
///
/// # 返回值
/// - `Result<Json<ApiResponse<ServerPlaylistBrowseResponse>>, ApiError>`：目录与歌单文件列表
#[utoipa::path(
    get,
    path = "/api/playlists/import/server-files",
    params(ServerPlaylistBrowseQuery),
    responses(
        (status = 200, description = "服务端目录与歌单文件清单", body = crate::api::response::ApiResponse<ServerPlaylistBrowseResponse>),
        (status = 403, description = "超出允许浏览的白名单目录"),
        (status = 404, description = "目录不存在")
    )
)]
pub async fn browse_server_playlists(
    State(state): State<AppState>,
    Query(query): Query<ServerPlaylistBrowseQuery>,
) -> Result<Json<ApiResponse<ServerPlaylistBrowseResponse>>, ApiError> {
    let allowed_raw = state.settings.library.browse_allowed_roots.clone();
    let allowed_canon: Vec<PathBuf> = allowed_raw
        .iter()
        .filter_map(|p| std::fs::canonicalize(p.trim()).ok())
        .collect();
    let requested = query
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if requested.is_none() && !allowed_raw.is_empty() {
        let mut directories = Vec::new();
        for canon in &allowed_canon {
            if !canon.is_dir() {
                continue;
            }
            let path_str = canon.to_string_lossy().into_owned();
            let name = canon
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| path_str.clone());
            directories.push(FsBrowseEntry {
                name,
                path: path_str,
                has_audio_hint: false,
            });
        }
        return Ok(Json(ApiResponse::ok(ServerPlaylistBrowseResponse {
            current_path: String::new(),
            parent_path: None,
            allowed_roots: allowed_raw,
            directories,
            files: Vec::new(),
        })));
    }

    let raw_target = match requested {
        Some(p) => p.to_string(),
        None => {
            if cfg!(windows) {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("C:\\"))
                    .to_string_lossy()
                    .into_owned()
            } else {
                "/".to_string()
            }
        }
    };

    let target = validate_allowed_server_path(&state.settings, &raw_target, true)?;
    let parent_path = target.parent().map(|parent| {
        if allowed_raw.is_empty() || allowed_canon.iter().any(|root| parent.starts_with(root)) {
            parent.to_string_lossy().into_owned()
        } else {
            String::new()
        }
    });

    let target_for_read = target.clone();
    let (directories, files) = tokio::task::spawn_blocking(move || {
        (
            list_child_directories(&target_for_read),
            discover_playlist_files(&target_for_read),
        )
    })
    .await
    .map_err(|err| ApiError::internal(format!("browse_playlists_join_failed:{err}")))?;

    Ok(Json(ApiResponse::ok(ServerPlaylistBrowseResponse {
        current_path: target.to_string_lossy().into_owned(),
        parent_path,
        allowed_roots: allowed_raw,
        directories,
        files,
    })))
}

/// 歌单导入 Dry-Run 预览：解析 5 种受支持格式并返回命中 / 歧义 / 缺失明细，不修改数据库。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：上传文本或服务端文件路径与可选前缀映射
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlaylistImportPreviewResult>>, ApiError>`：Dry-Run 匹配预览
#[utoipa::path(
    post,
    path = "/api/playlists/import/preview",
    request_body = PlaylistImportPreviewRequest,
    responses(
        (status = 200, description = "歌单导入 Dry-Run 预览结果", body = crate::api::response::ApiResponse<PlaylistImportPreviewResult>),
        (status = 400, description = "参数或歌单内容无效"),
        (status = 403, description = "服务端路径超出白名单")
    )
)]
pub async fn preview_import(
    State(state): State<AppState>,
    Json(request): Json<PlaylistImportPreviewRequest>,
) -> Result<Json<ApiResponse<PlaylistImportPreviewResult>>, ApiError> {
    let (content, file_name) = if let Some(server_path) = request
        .server_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let validated = validate_allowed_server_path(&state.settings, server_path, false)?;
        let derived_name = request.file_name.clone().or_else(|| {
            validated
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
        });
        let validated_clone = validated.clone();
        let text = tokio::task::spawn_blocking(move || read_server_playlist_text(&validated_clone))
            .await
            .map_err(|err| ApiError::internal(format!("read_playlist_join_failed:{err}")))??;
        (text, derived_name)
    } else if let Some(content) = request.content {
        if content.len() as u64 > MAX_PLAYLIST_FILE_BYTES {
            return Err(ApiError::invalid_request("playlist_content_too_large"));
        }
        (content, request.file_name)
    } else {
        return Err(ApiError::invalid_request("import_source_required"));
    };

    let options = ImportMatchOptions {
        path_prefix_from: request.path_prefix_from,
        path_prefix_to: request.path_prefix_to,
    };
    let preview = state
        .playlists
        .preview_import(&content, request.format, file_name.as_deref(), &options)
        .await
        .map_err(map_playlist_error)?;

    Ok(Json(ApiResponse::ok(preview)))
}

/// 提交确认后的导入结果并保存为静态歌单。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：目标歌单名、歌曲 ID 列表与冲突策略
///
/// # 返回值
/// - `Result<Json<ApiResponse<ImportCommitResult>>, ApiError>`：提交结果
#[utoipa::path(
    post,
    path = "/api/playlists/import",
    request_body = PlaylistImportCommitRequest,
    responses(
        (status = 200, description = "歌单导入完成", body = crate::api::response::ApiResponse<ImportCommitResult>),
        (status = 400, description = "歌单名无效")
    )
)]
pub async fn commit_import(
    State(state): State<AppState>,
    Json(request): Json<PlaylistImportCommitRequest>,
) -> Result<Json<ApiResponse<ImportCommitResult>>, ApiError> {
    let result = state
        .playlists
        .commit_import(
            &request.name,
            request.description.as_deref(),
            &request.song_ids,
            request.conflict_strategy,
        )
        .await
        .map_err(map_playlist_error)?;
    Ok(Json(ApiResponse::ok(result)))
}

/// 批量导入服务端目录下的全部或选定歌单文件（单次构建曲库匹配索引，高效批量导入）。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：服务端目录路径、可选文件名白名单、前缀映射与冲突策略
///
/// # 返回值
/// - `Result<Json<ApiResponse<BatchImportServerDirResponse>>, ApiError>`：逐文件批量导入汇总
#[utoipa::path(
    post,
    path = "/api/playlists/import/server-dir",
    request_body = BatchImportServerDirRequest,
    responses(
        (status = 200, description = "批量导入完成", body = crate::api::response::ApiResponse<BatchImportServerDirResponse>),
        (status = 403, description = "服务端路径超出白名单"),
        (status = 404, description = "目标目录不存在")
    )
)]
pub async fn batch_import_server_dir(
    State(state): State<AppState>,
    Json(request): Json<BatchImportServerDirRequest>,
) -> Result<Json<ApiResponse<BatchImportServerDirResponse>>, ApiError> {
    let dir = validate_allowed_server_path(&state.settings, &request.dir_path, true)?;
    let dir_clone = dir.clone();
    let discovered = tokio::task::spawn_blocking(move || discover_playlist_files(&dir_clone))
        .await
        .map_err(|err| ApiError::internal(format!("discover_playlists_join_failed:{err}")))?;

    let filter: HashSet<String> = request
        .file_names
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let targets: Vec<ServerPlaylistFileEntry> = if filter.is_empty() {
        discovered
    } else {
        discovered
            .into_iter()
            .filter(|f| filter.contains(&f.name))
            .collect()
    };

    let index = state
        .playlists
        .load_match_index()
        .await
        .map_err(map_playlist_error)?;
    let options = ImportMatchOptions {
        path_prefix_from: request.path_prefix_from,
        path_prefix_to: request.path_prefix_to,
    };

    let mut items = Vec::with_capacity(targets.len());
    let mut imported_playlists = 0usize;
    let mut imported_songs = 0usize;

    for file in targets {
        let path_buf = PathBuf::from(&file.path);
        let text =
            match tokio::task::spawn_blocking(move || read_server_playlist_text(&path_buf)).await {
                Ok(Ok(t)) => t,
                Ok(Err(err)) => {
                    items.push(BatchImportFileResult {
                        file_name: file.name,
                        playlist_name: String::new(),
                        total_entries: 0,
                        matched_count: 0,
                        ambiguous_count: 0,
                        missing_count: 0,
                        skipped: true,
                        error: Some(err.msg),
                    });
                    continue;
                }
                Err(err) => {
                    items.push(BatchImportFileResult {
                        file_name: file.name,
                        playlist_name: String::new(),
                        total_entries: 0,
                        matched_count: 0,
                        ambiguous_count: 0,
                        missing_count: 0,
                        skipped: true,
                        error: Some(err.to_string()),
                    });
                    continue;
                }
            };

        let preview =
            match index.preview_content(&text, Some(file.format), Some(&file.name), &options) {
                Ok(p) => p,
                Err(err) => {
                    items.push(BatchImportFileResult {
                        file_name: file.name,
                        playlist_name: String::new(),
                        total_entries: 0,
                        matched_count: 0,
                        ambiguous_count: 0,
                        missing_count: 0,
                        skipped: true,
                        error: Some(err.to_string()),
                    });
                    continue;
                }
            };

        match state
            .playlists
            .commit_import(
                &preview.suggested_name,
                preview.description.as_deref(),
                &preview.matched_song_ids,
                request.conflict_strategy,
            )
            .await
        {
            Ok(committed) => {
                if !committed.skipped {
                    imported_playlists += 1;
                    imported_songs += committed.imported_count;
                }
                items.push(BatchImportFileResult {
                    file_name: file.name,
                    playlist_name: committed.name,
                    total_entries: preview.total_entries,
                    matched_count: preview.matched_count,
                    ambiguous_count: preview.ambiguous_count,
                    missing_count: preview.missing_count,
                    skipped: committed.skipped,
                    error: None,
                });
            }
            Err(err) => {
                items.push(BatchImportFileResult {
                    file_name: file.name,
                    playlist_name: preview.suggested_name,
                    total_entries: preview.total_entries,
                    matched_count: preview.matched_count,
                    ambiguous_count: preview.ambiguous_count,
                    missing_count: preview.missing_count,
                    skipped: true,
                    error: Some(err.to_string()),
                });
            }
        }
    }

    Ok(Json(ApiResponse::ok(BatchImportServerDirResponse {
        items,
        imported_playlists,
        imported_songs,
    })))
}

/// 将任意类型歌单导出下载为 M3U8 / Melo JSON / PLS / XSPF / CSV 文件。
///
/// # 参数
/// - `state`：应用状态
/// - `name`：歌单名
/// - `query`：目标格式与路径策略（默认 `m3u8` + `relative`）
///
/// # 返回值
/// - `Result<Response, ApiError>`：带 `Content-Disposition` 的 UTF-8 文件响应
#[utoipa::path(
    get,
    path = "/api/playlists/{name}/export",
    params(
        ("name" = String, Path, description = "歌单名"),
        PlaylistExportQuery
    ),
    responses(
        (status = 200, description = "歌单文件下载流", content_type = "text/plain"),
        (status = 400, description = "不支持的导出格式或路径策略"),
        (status = 404, description = "歌单不存在")
    )
)]
pub async fn export_playlist(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(query): Query<PlaylistExportQuery>,
) -> Result<Response, ApiError> {
    let format = match query
        .format
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => PlaylistFileFormat::M3u8,
        Some(raw) => PlaylistFileFormat::parse_str(raw)
            .ok_or_else(|| ApiError::invalid_request(format!("invalid_export_format:{raw}")))?,
    };
    let path_mode = ExportPathMode::parse_optional(query.path_mode.as_deref())
        .map_err(ApiError::invalid_request)?;

    let exported = state
        .playlists
        .export_playlist(&name, format, path_mode)
        .await
        .map_err(map_playlist_error)?;

    let encoded_name = encode_rfc5987_filename(&exported.file_name);
    let fallback_name = format!("playlist.{}", format.extension());
    let disposition =
        format!("attachment; filename=\"{fallback_name}\"; filename*=UTF-8''{encoded_name}");

    let mut response = (StatusCode::OK, exported.content).into_response();
    if let Ok(ct) = HeaderValue::from_str(exported.content_type) {
        response.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cd) = HeaderValue::from_str(&disposition) {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, cd);
    }
    Ok(response)
}
