//! melo-mcp：stdio MCP server 入口。

use melo::mcp::run_stdio_server;

/// 启动 stdio MCP 服务（阻塞至 stdin EOF）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - 无；失败时非零退出
#[tokio::main]
async fn main() {
    if let Err(err) = run_stdio_server().await {
        eprintln!("melo-mcp failed: {err}");
        std::process::exit(1);
    }
}
