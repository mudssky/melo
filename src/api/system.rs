use std::path::{Component, Path, PathBuf};

use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::daemon::auth::AuthPrincipal;
use crate::domain::library::repository::{ServerRuntimeConfig, UpdateServerRuntimeConfigInput};

/// 健康检查响应（匿名可访问，适配 Gatus /反代 / systemd 探活）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct HealthResponse {
    /// 服务状态（`ok` / `degraded`）。
    pub status: String,
    /// 当前实例 ID。
    pub instance_id: String,
    /// 当前 Melo 版本。
    pub version: String,
    /// 已运行时长（秒）。
    pub uptime_seconds: u64,
    /// 数据库探针是否正常。
    pub db_ok: bool,
    /// 当前是否存在活跃的后台曲库扫描任务。
    pub scanning: bool,
}

/// daemon 系统状态响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct DaemonStatusResponse {
    /// 当前实例 ID。
    pub instance_id: String,
    /// 当前进程 ID。
    pub pid: u32,
    /// daemon 启动时间。
    pub started_at: String,
    /// 当前 Melo 版本。
    pub version: String,
    /// 当前后端名。
    pub backend: String,
    /// 固定日志文件路径。
    pub log_path: String,
    /// 是否已收到关闭请求。
    pub shutdown_requested: bool,
}

/// 服务端目录浏览请求参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct FsBrowseQuery {
    /// 目标目录绝对路径；留空时返回允许根列表或默认根目录。
    pub path: Option<String>,
}

/// 服务端目录浏览单项。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct FsBrowseEntry {
    /// 目录显示名。
    pub name: String,
    /// 目录完整绝对路径。
    pub path: String,
    /// 浅层探测是否直接包含常见音频文件（用于 UI 辅助提示）。
    pub has_audio_hint: bool,
}

/// 服务端目录浏览响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct FsBrowseResponse {
    /// 当前浏览路径（若处于白名单虚拟顶层列表则为空字符串）。
    pub current_path: String,
    /// 上一级目录路径（无法再向上返回时为 `None`）。
    pub parent_path: Option<String>,
    /// 当前生效的允许浏览根路径白名单（空表示未限制）。
    pub allowed_roots: Vec<String>,
    /// 子目录列表（按名称排序）。
    pub entries: Vec<FsBrowseEntry>,
}

/// 返回 daemon 健康状态（同时挂载于 `/api/health` 与 `/api/system/health`）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<HealthResponse>>`：健康检查响应
#[utoipa::path(
    get,
    path = "/api/system/health",
    security(()),
    responses(
        (status = 200, description = "daemon 健康状态", body = crate::api::response::ApiResponse<HealthResponse>)
    )
)]
pub async fn health(State(state): State<AppState>) -> Json<ApiResponse<HealthResponse>> {
    let sys = state.system_status();
    let db_ok = state.library.repository().library_stats().await.is_ok();
    let status = if db_ok { "ok" } else { "degraded" }.to_string();
    Json(ApiResponse::ok(HealthResponse {
        status,
        instance_id: sys.instance_id,
        version: sys.version,
        uptime_seconds: state.uptime_seconds(),
        db_ok,
        scanning: state.scan_manager.is_running(),
    }))
}

/// 返回 daemon 的系统身份与运行状态。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<DaemonStatusResponse>>`：系统状态响应
#[utoipa::path(
    get,
    path = "/api/system/status",
    responses(
        (status = 200, description = "daemon 系统状态", body = crate::api::response::ApiResponse<DaemonStatusResponse>)
    )
)]
pub async fn status(State(state): State<AppState>) -> Json<ApiResponse<DaemonStatusResponse>> {
    Json(ApiResponse::ok(state.system_status()))
}

/// 请求 daemon 优雅退出。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `(StatusCode, Json<ApiResponse<serde_json::Value>>)`：接受关闭请求时返回统一成功响应
#[utoipa::path(
    post,
    path = "/api/system/shutdown",
    responses(
        (status = 202, description = "daemon 已收到关闭请求", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn shutdown(
    State(state): State<AppState>,
) -> (StatusCode, Json<ApiResponse<serde_json::Value>>) {
    state.request_shutdown();
    (StatusCode::ACCEPTED, Json(ApiResponse::ok_empty()))
}

/// 返回脱敏后的生效配置。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<serde_json::Value>>`：脱敏配置
#[utoipa::path(
    get,
    path = "/api/system/config",
    responses(
        (status = 200, description = "脱敏后的生效配置", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn config(State(state): State<AppState>) -> Json<ApiResponse<serde_json::Value>> {
    let mut payload = public_settings_value(&state.settings);
    if let Ok(runtime_cfg) = state.library.repository().get_server_runtime_config().await {
        if let Some(library) = payload
            .get_mut("library")
            .and_then(serde_json::Value::as_object_mut)
        {
            library.insert(
                "read_only".to_string(),
                serde_json::Value::Bool(runtime_cfg.default_read_only),
            );
            library.insert(
                "scan_on_startup".to_string(),
                serde_json::Value::Bool(runtime_cfg.scan_on_startup),
            );
            library.insert(
                "scan_interval_minutes".to_string(),
                serde_json::json!(runtime_cfg.scan_interval_minutes),
            );
            library.insert(
                "scan_concurrency".to_string(),
                serde_json::json!(runtime_cfg.scan_concurrency),
            );
            library.insert(
                "sidecar_priority".to_string(),
                serde_json::Value::String(runtime_cfg.sidecar_priority.as_str().to_string()),
            );
        }
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(
                "runtime_settings".to_string(),
                serde_json::to_value(&runtime_cfg).unwrap_or(serde_json::Value::Null),
            );
        }
    }
    if let Some(stream) = payload
        .get_mut("stream")
        .and_then(serde_json::Value::as_object_mut)
    {
        stream.insert(
            "transcode_available".to_string(),
            serde_json::Value::Bool(state.transcoder.is_available()),
        );
        stream.insert(
            "ffmpeg_version".to_string(),
            state
                .transcoder
                .ffmpeg_version()
                .map(|v| serde_json::Value::String(v.to_string()))
                .unwrap_or(serde_json::Value::Null),
        );
        stream.insert(
            "supported_qualities".to_string(),
            serde_json::json!(["original", "high", "balanced", "saver"]),
        );
        stream.insert(
            "supported_formats".to_string(),
            serde_json::json!(state.transcoder.supported_formats()),
        );
        stream.insert(
            "default_format".to_string(),
            serde_json::Value::String(state.transcoder.select_format(None).as_str().to_string()),
        );
    }
    Json(ApiResponse::ok(payload))
}

/// 查询服务端运行态配置（含实际生效的 `config.toml` 路径、来源与 SQLite 运行态覆盖项）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<ServerRuntimeConfig>>, ApiError>`：运行态服务端配置快照
#[utoipa::path(
    get,
    path = "/api/system/runtime-config",
    responses(
        (status = 200, description = "服务端运行态配置与路径摘要", body = crate::api::response::ApiResponse<ServerRuntimeConfig>),
        (status = 500, description = "读取失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn get_runtime_config(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<ServerRuntimeConfig>>, ApiError> {
    let cfg = state
        .library
        .repository()
        .get_server_runtime_config()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(cfg)))
}

/// 更新服务端运行态配置（纯 SQLite 持久化，热生效且重启不丢，绝不反向改写 `config.toml`）。
///
/// # 参数
/// - `state`：应用状态
/// - `payload`：待更新的运行态字段或 `reset_to_file` 重置指令
///
/// # 返回值
/// - `Result<Json<ApiResponse<ServerRuntimeConfig>>, ApiError>`：更新后的运行态配置快照
#[utoipa::path(
    put,
    path = "/api/system/runtime-config",
    request_body = UpdateServerRuntimeConfigInput,
    responses(
        (status = 200, description = "已更新的服务端运行态配置", body = crate::api::response::ApiResponse<ServerRuntimeConfig>),
        (status = 500, description = "保存失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn update_runtime_config(
    State(state): State<AppState>,
    Json(payload): Json<UpdateServerRuntimeConfigInput>,
) -> Result<Json<ApiResponse<ServerRuntimeConfig>>, ApiError> {
    let cfg = state
        .library
        .repository()
        .update_server_runtime_config(&payload)
        .await
        .map_err(ApiError::from)?;
    state
        .sync_library_scan_schedule(cfg.scan_interval_minutes)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(cfg)))
}

/// 浏览服务端可见目录（供 Web 端可视化点选曲库根目录）。
///
/// 安全约束：
/// - 必须通过鉴权中间件保护；
/// - 拒绝包含 `..` 的路径穿越；
/// - 若配置了 `library.browse_allowed_roots`，严格限制只能在白名单目录及其子树内浏览。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：目标目录参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<FsBrowseResponse>>, ApiError>`：子目录列表
#[utoipa::path(
    get,
    path = "/api/system/fs/browse",
    params(FsBrowseQuery),
    responses(
        (status = 200, description = "服务端目录浏览结果", body = crate::api::response::ApiResponse<FsBrowseResponse>),
        (status = 403, description = "超出允许浏览的根路径白名单"),
        (status = 404, description = "目标目录不存在")
    )
)]
pub async fn browse_fs(
    State(state): State<AppState>,
    Query(query): Query<FsBrowseQuery>,
) -> Result<Json<ApiResponse<FsBrowseResponse>>, ApiError> {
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

    // 若未指定路径且配置了白名单根路径，直接返回白名单目录作为顶层可选入口。
    if requested.is_none() && !allowed_raw.is_empty() {
        let mut entries = Vec::new();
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
            entries.push(FsBrowseEntry {
                name,
                path: path_str,
                has_audio_hint: directory_has_audio_hint(canon),
            });
        }
        return Ok(Json(ApiResponse::ok(FsBrowseResponse {
            current_path: String::new(),
            parent_path: None,
            allowed_roots: allowed_raw,
            entries,
        })));
    }

    let raw_target = match requested {
        Some(path) => {
            if Path::new(path)
                .components()
                .any(|c| matches!(c, Component::ParentDir))
            {
                return Err(ApiError {
                    status: StatusCode::FORBIDDEN,
                    code: 1403,
                    msg: "browse_path_traversal_forbidden".to_string(),
                    data: None,
                });
            }
            PathBuf::from(path)
        }
        None => {
            if cfg!(windows) {
                dirs::home_dir().unwrap_or_else(|| PathBuf::from("C:\\"))
            } else {
                PathBuf::from("/")
            }
        }
    };

    let target = std::fs::canonicalize(&raw_target).map_err(|_| {
        ApiError::not_found(format!("browse_path_not_found:{}", raw_target.display()))
    })?;

    if !target.is_dir() {
        return Err(ApiError::invalid_request("browse_path_not_directory"));
    }

    if !allowed_raw.is_empty() && !allowed_canon.iter().any(|root| target.starts_with(root)) {
        return Err(ApiError {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg: "browse_path_outside_allowed_roots".to_string(),
            data: None,
        });
    }

    let parent_path = target.parent().map(|parent| {
        if allowed_raw.is_empty() || allowed_canon.iter().any(|root| parent.starts_with(root)) {
            parent.to_string_lossy().into_owned()
        } else {
            // 已经到达某个白名单根，再向上退回白名单虚拟顶层（空串）
            String::new()
        }
    });

    let target_for_read = target.clone();
    let entries = tokio::task::spawn_blocking(move || list_child_directories(&target_for_read))
        .await
        .map_err(|err| ApiError::internal(format!("browse_join_failed:{err}")))?;

    Ok(Json(ApiResponse::ok(FsBrowseResponse {
        current_path: target.to_string_lossy().into_owned(),
        parent_path,
        allowed_roots: allowed_raw,
        entries,
    })))
}

/// 校验服务端路径是否在允许浏览的白名单内且不含 `..` 路径穿越。
///
/// # 参数
/// - `settings`：全局配置（读取 `library.browse_allowed_roots`）
/// - `raw_path`：请求路径文本
/// - `expect_dir`：`true` 要求为目录，`false` 要求为普通文件
///
/// # 返回值
/// - `Result<PathBuf, ApiError>`：规范化（`canonicalize`）后的安全路径
pub(crate) fn validate_allowed_server_path(
    settings: &crate::core::config::settings::Settings,
    raw_path: &str,
    expect_dir: bool,
) -> Result<PathBuf, ApiError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(ApiError::invalid_request("server_path_empty"));
    }
    if Path::new(trimmed)
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(ApiError {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg: "browse_path_traversal_forbidden".to_string(),
            data: None,
        });
    }
    let target = std::fs::canonicalize(trimmed)
        .map_err(|_| ApiError::not_found(format!("browse_path_not_found:{trimmed}")))?;
    if expect_dir && !target.is_dir() {
        return Err(ApiError::invalid_request("browse_path_not_directory"));
    }
    if !expect_dir && !target.is_file() {
        return Err(ApiError::invalid_request("server_path_not_file"));
    }
    let allowed_raw = &settings.library.browse_allowed_roots;
    if !allowed_raw.is_empty() {
        let allowed_canon: Vec<PathBuf> = allowed_raw
            .iter()
            .filter_map(|p| std::fs::canonicalize(p.trim()).ok())
            .collect();
        if !allowed_canon.iter().any(|root| target.starts_with(root)) {
            return Err(ApiError {
                status: StatusCode::FORBIDDEN,
                code: 1403,
                msg: "browse_path_outside_allowed_roots".to_string(),
                data: None,
            });
        }
    }
    Ok(target)
}

/// 读取指定目录下的所有可见子目录，按名称不区分大小写排序。
pub(crate) fn list_child_directories(dir: &Path) -> Vec<FsBrowseEntry> {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        let is_dir = file_type.is_dir();
        if !is_dir {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        entries.push(FsBrowseEntry {
            name,
            path: path.to_string_lossy().into_owned(),
            has_audio_hint: directory_has_audio_hint(&path),
        });
    }
    entries.sort_by_key(|a| a.name.to_ascii_lowercase());
    entries
}

/// 轻量浅层探测目录内前 32 项中是否直接包含音频文件，辅助前端展示音乐目录提示。
fn directory_has_audio_hint(dir: &Path) -> bool {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in read_dir.take(32).flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_file())
            && crate::domain::open::formats::is_supported_audio_path(&path)
        {
            return true;
        }
    }
    false
}

/// 当前鉴权主体响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct MeResponse {
    /// 当前是否已通过鉴权（个人模式恒为 true）。
    pub authenticated: bool,
    /// 是否启用了远端 Bearer Token 鉴权。
    pub auth_enabled: bool,
}

/// 返回当前鉴权状态。
///
/// # 参数
/// - `state`：应用状态
/// - `principal`：中间件注入的主体
///
/// # 返回值
/// - `Json<ApiResponse<MeResponse>>`：鉴权状态
#[utoipa::path(
    get,
    path = "/api/system/me",
    responses(
        (status = 200, description = "当前鉴权状态", body = crate::api::response::ApiResponse<MeResponse>),
        (status = 401, description = "未认证")
    )
)]
pub async fn me(
    State(state): State<AppState>,
    Extension(principal): Extension<AuthPrincipal>,
) -> Json<ApiResponse<MeResponse>> {
    Json(ApiResponse::ok(MeResponse {
        authenticated: principal.authenticated,
        auth_enabled: state.settings.auth.enabled,
    }))
}

/// 查询外部 CLI 工具链（`ffmpeg` / `yt-dlp`）可用状态、生效来源与解析路径。
#[utoipa::path(
    get,
    path = "/api/system/tools",
    responses(
        (status = 200, description = "外部工具链状态", body = crate::api::response::ApiResponse<crate::domain::tools::SystemToolsResponse>)
    )
)]
pub async fn get_system_tools(
    State(state): State<AppState>,
) -> Json<ApiResponse<crate::domain::tools::SystemToolsResponse>> {
    let settings = state.library.settings().clone();
    let transcoder = state.transcoder.clone();
    let refresh_settings = settings.clone();
    let (tools, _) = tokio::join!(
        crate::domain::tools::inspect_system_tools(&settings),
        tokio::task::spawn_blocking(move || transcoder.refresh_ffmpeg(&refresh_settings)),
    );
    Json(ApiResponse::ok(tools))
}

/// 从官方 GitHub Release 下载最新独立 `yt-dlp` 二进制（校验 `SHA2-256SUMS` 与 `--version`），
/// 原子写入 `{data_dir}/tools/yt-dlp` 立即生效。
#[utoipa::path(
    post,
    path = "/api/system/tools/yt-dlp/update",
    responses(
        (status = 200, description = "托管版 yt-dlp 更新结果", body = crate::api::response::ApiResponse<crate::domain::tools::UpdateYtdlpResponse>)
    )
)]
pub async fn update_managed_ytdlp(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<crate::domain::tools::UpdateYtdlpResponse>>, ApiError> {
    let proxy = state.settings.plugins.proxy_url.as_deref();
    let res =
        crate::domain::tools::install_or_update_managed_ytdlp(state.library.settings(), proxy)
            .await
            .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(res)))
}

/// 移除 `{data_dir}/tools/yt-dlp` 托管二进制，恢复复用宿主机系统 `PATH` 中的 `yt-dlp`。
#[utoipa::path(
    delete,
    path = "/api/system/tools/yt-dlp/managed",
    responses(
        (status = 200, description = "移除后的工具链状态", body = crate::api::response::ApiResponse<crate::domain::tools::SystemToolsResponse>)
    )
)]
pub async fn delete_managed_ytdlp(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<crate::domain::tools::SystemToolsResponse>>, ApiError> {
    let res = crate::domain::tools::remove_managed_ytdlp(state.library.settings())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(res)))
}

/// 从 `ffmpeg-static` GitHub Release 下载当前平台静态 `ffmpeg`（校验 `sha256` 与 `-version`），
/// 原子写入 `{data_dir}/tools/ffmpeg` 并热刷新转码调度器立即生效。
#[utoipa::path(
    post,
    path = "/api/system/tools/ffmpeg/update",
    responses(
        (status = 200, description = "托管版 ffmpeg 更新结果", body = crate::api::response::ApiResponse<crate::domain::tools::UpdateFfmpegResponse>)
    )
)]
pub async fn update_managed_ffmpeg(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<crate::domain::tools::UpdateFfmpegResponse>>, ApiError> {
    let proxy = state.settings.plugins.proxy_url.as_deref();
    let settings = state.library.settings().clone();
    let res = crate::domain::tools::install_or_update_managed_ffmpeg(&settings, proxy)
        .await
        .map_err(ApiError::from)?;
    let transcoder = state.transcoder.clone();
    let _ = tokio::task::spawn_blocking(move || transcoder.refresh_ffmpeg(&settings)).await;
    Ok(Json(ApiResponse::ok(res)))
}

/// 移除 `{data_dir}/tools/ffmpeg` 托管二进制，恢复复用宿主机系统 `PATH` 中的 `ffmpeg` 并热刷新转码调度器。
#[utoipa::path(
    delete,
    path = "/api/system/tools/ffmpeg/managed",
    responses(
        (status = 200, description = "移除后的工具链状态", body = crate::api::response::ApiResponse<crate::domain::tools::SystemToolsResponse>)
    )
)]
pub async fn delete_managed_ffmpeg(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<crate::domain::tools::SystemToolsResponse>>, ApiError> {
    let settings = state.library.settings().clone();
    let res = crate::domain::tools::remove_managed_ffmpeg(&settings)
        .await
        .map_err(ApiError::from)?;
    let transcoder = state.transcoder.clone();
    let _ = tokio::task::spawn_blocking(move || transcoder.refresh_ffmpeg(&settings)).await;
    Ok(Json(ApiResponse::ok(res)))
}

/// 将生效配置序列化为可对外暴露的 JSON 值。
///
/// 严禁输出任何 token/password 明文字段。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `serde_json::Value`：脱敏后的配置快照
pub fn public_settings_value(
    settings: &crate::core::config::settings::Settings,
) -> serde_json::Value {
    let meta = &settings.runtime_meta;
    let config_path = if !meta.config_path.as_os_str().is_empty() {
        meta.config_path.to_string_lossy().into_owned()
    } else {
        settings
            .config_base_dir()
            .join("config.toml")
            .to_string_lossy()
            .into_owned()
    };
    serde_json::json!({
        "runtime_paths": {
            "config_path": config_path,
            "config_source": meta.config_source.as_str(),
            "config_exists": meta.config_exists,
            "data_dir": settings.config_base_dir().to_string_lossy().into_owned(),
            "database_path": settings.database.path.as_str(),
            "env_data_dir": meta.env_data_dir.as_ref().map(|p| p.to_string_lossy().into_owned()),
        },
        "database": {
            "path": settings.database.path.as_str(),
        },
        "daemon": {
            "host": settings.daemon.host,
            "base_port": settings.daemon.base_port,
            "port_search_limit": settings.daemon.port_search_limit,
            "docs": settings.daemon.docs.as_str(),
            "web_dist_dir": settings.daemon.web_dist_dir.as_ref().map(|p| p.as_str()),
        },
        "logging": {
            "level": settings.logging.level.as_str(),
            "terminal_format": settings.logging.terminal_format.as_str(),
            "file_format": settings.logging.file_format.as_str(),
            "prefix_enabled": settings.logging.prefix_enabled,
            "cli_prefix": settings.logging.cli_prefix,
            "daemon_prefix": settings.logging.daemon_prefix,
        },
        "player": {
            "backend": settings.player.backend,
            "volume": settings.player.volume,
            "default_mode": settings.player.default_mode.as_str(),
            "exclusive_mode": settings.player.exclusive_mode,
            "output_device": settings.player.output_device,
            "restore_last_session": settings.player.restore_last_session,
            "resume_after_restore": settings.player.resume_after_restore,
        },
        "stream": {
            "transcode_enabled": settings.stream.transcode_enabled,
            "transcode_cache_dir": settings.stream.transcode_cache_dir.as_str(),
            "transcode_cache_max_bytes": settings.stream.transcode_cache_max_bytes,
            "transcode_max_concurrency": settings.stream.transcode_max_concurrency,
            "transcode_timeout_secs": settings.stream.transcode_timeout_secs,
        },
        "library": {
            "read_only": settings.library.read_only,
            "metadata_save_strategy": settings.library.metadata_save_strategy.as_str(),
            "cover_save_strategy": settings.library.cover_save_strategy.as_str(),
            "lyrics_save_strategy": settings.library.lyrics_save_strategy.as_str(),
            "scan_on_startup": settings.library.scan_on_startup,
            "scan_interval_minutes": settings.library.scan_interval_minutes,
            "scan_concurrency": settings.library.scan_concurrency,
            "browse_allowed_roots": settings.library.browse_allowed_roots,
        },
        "open": {
            "scan_current_dir": settings.open.scan_current_dir,
            "max_depth": settings.open.max_depth,
            "prewarm_limit": settings.open.prewarm_limit,
            "background_jobs": settings.open.background_jobs,
        },
        "cli": {
            "locale": settings.cli.locale,
        },
        "tui": {
            "show_footer_hints": settings.tui.show_footer_hints,
        },
        "playlists": {
            "ephemeral": {
                "default_ttl_seconds": settings.playlists.ephemeral.default_ttl_seconds,
            },
        },
    })
}
