use axum::{Extension, Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::daemon::auth::AuthPrincipal;

/// 健康检查响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct HealthResponse {
    /// 服务状态。
    pub status: String,
    /// 当前实例 ID。
    pub instance_id: String,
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

/// 返回 daemon 健康状态。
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
    Json(ApiResponse::ok(HealthResponse {
        status: "ok".to_string(),
        instance_id: state.system_status().instance_id,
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
    Json(ApiResponse::ok(public_settings_value(&state.settings)))
}

/// 当前鉴权主体（角色）响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct MeResponse {
    /// 当前角色：`admin` 或 `listener`；鉴权关闭时为 `admin`。
    pub role: String,
    /// 是否启用了鉴权。
    pub auth_enabled: bool,
    /// 分享链 id（非分享主体时为 null）。
    pub share_id: Option<String>,
    /// 分享 scope kind。
    pub share_scope: Option<String>,
}

/// 返回当前 token 对应角色，供 Web 藏写入口。
///
/// # 参数
/// - `state`：应用状态
/// - `principal`：中间件注入的主体
///
/// # 返回值
/// - `Json<ApiResponse<MeResponse>>`：角色信息
#[utoipa::path(
    get,
    path = "/api/system/me",
    responses(
        (status = 200, description = "当前鉴权主体", body = crate::api::response::ApiResponse<MeResponse>),
        (status = 401, description = "未认证")
    )
)]
pub async fn me(
    State(state): State<AppState>,
    Extension(principal): Extension<AuthPrincipal>,
) -> Json<ApiResponse<MeResponse>> {
    Json(ApiResponse::ok(MeResponse {
        role: principal.role.as_str().to_string(),
        auth_enabled: state.settings.auth.enabled,
        share_id: principal.share.as_ref().map(|s| s.id.clone()),
        share_scope: principal.share.as_ref().map(|s| s.scope_kind.clone()),
    }))
}

/// 将生效配置序列化为可对外暴露的 JSON 值。
///
/// 一期无 secret 字段；若未来出现 token/password 类字段，在此统一替换为 `"***"`。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `serde_json::Value`：脱敏后的配置快照
pub fn public_settings_value(
    settings: &crate::core::config::settings::Settings,
) -> serde_json::Value {
    serde_json::json!({
        "database": {
            "path": settings.database.path.as_str(),
        },
        "daemon": {
            "host": settings.daemon.host,
            "base_port": settings.daemon.base_port,
            "port_search_limit": settings.daemon.port_search_limit,
            "docs": settings.daemon.docs.as_str(),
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
            "restore_last_session": settings.player.restore_last_session,
            "resume_after_restore": settings.player.resume_after_restore,
            "mpv": {
                "path": settings.player.mpv.path,
                "ipc_dir": settings.player.mpv.ipc_dir,
                "extra_args": settings.player.mpv.extra_args,
            },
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
