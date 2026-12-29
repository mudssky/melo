//! 基于官方 `rmcp` SDK 的 Melo MCP 服务端入口（同时支持 stdio 与 daemon 内置 Streamable HTTP `/mcp`）。
//!
//! - stdio 模式（`melo-mcp`）：所有日志强制输出至 `stderr`，确保 `stdout` 仅承载纯净 MCP JSON-RPC 帧；
//! - HTTP 模式（`melo daemon` `/mcp`）：复用同一套 `MeloMcpServer` 工具面与进程内 API 路由，零逻辑复制。

pub mod tools;

use std::io;
use std::sync::Arc;

use rmcp::ServiceExt;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::tower::{
    StreamableHttpServerConfig, StreamableHttpService,
};
use tokio_util::sync::CancellationToken;

use crate::cli::client::ApiClient;
use crate::core::error::{MeloError, MeloResult};
pub use crate::mcp::tools::{MeloMcpServer, V2_MCP_TOOL_NAMES};

/// 启动基于官方 `rmcp` 的 stdio MCP 服务（阻塞至 stdin EOF 或对端关闭）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<()>`：正常结束返回 `Ok(())`，传输/初始化失败返回错误
pub async fn run_stdio_server() -> MeloResult<()> {
    let _ = tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();

    let server = MeloMcpServer::new();
    let running = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|err| MeloError::Message(format!("rmcp_serve_failed: {err}")))?;
    let _ = running
        .waiting()
        .await
        .map_err(|err| MeloError::Message(format!("rmcp_wait_failed: {err}")))?;
    Ok(())
}

/// 构造供 `melo daemon` 挂载在 `/mcp` 的 Streamable HTTP `tower::Service`。
///
/// 设计约束：
/// - 与 stdio `melo-mcp` 共享同一套 `MeloMcpServer` 10 工具定义与领域校验；
/// - 通过进程内 `ApiClient::in_process` 直调 daemon 内部 API 路由，不依赖 `MELO_BASE_URL` 或 loopback 端口；
/// - 禁用 `rmcp` 默认仅限 loopback 的 Host 白名单（外层已由 `origin_guard` + `auth_middleware` 保护），
///   以便兼容反代域名（如 `http://melo.internal/mcp`）与局域网监听地址。
///
/// # 参数
/// - `api_router`：已完成状态绑定的内部 API `Router`
/// - `cancellation_token`：随 daemon 优雅退出触发的取消令牌（用于收尾 SSE 会话）
///
/// # 返回值
/// - `StreamableHttpService<MeloMcpServer, LocalSessionManager>`：可直接通过 Axum `route_service` 挂载的服务
pub fn build_streamable_http_service(
    api_router: axum::Router,
    cancellation_token: CancellationToken,
) -> StreamableHttpService<MeloMcpServer, LocalSessionManager> {
    let client = ApiClient::in_process(api_router);
    let config = StreamableHttpServerConfig::default()
        .disable_allowed_hosts()
        .with_cancellation_token(cancellation_token);
    StreamableHttpService::new(
        move || Ok(MeloMcpServer::with_client(client.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    )
}

#[cfg(test)]
mod tests;
