//! 基于官方 `rmcp` SDK 的 Melo stdio MCP 服务端入口。
//!
//! 所有日志强制输出至 `stderr`，确保 `stdout` 仅承载纯净 MCP JSON-RPC 帧。

pub mod tools;

use std::io;

use rmcp::ServiceExt;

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

#[cfg(test)]
mod tests;
