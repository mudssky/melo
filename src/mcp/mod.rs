//! Melo stdio MCP server：tools 与 `tools_catalog` 同构，业务只经 `ApiClient`。

pub mod protocol;
pub mod tools;

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use tracing::{debug, warn};

use crate::core::error::MeloResult;
use crate::mcp::protocol::{
    JsonRpcId, JsonRpcRequest, JsonRpcResponse, PROTOCOL_VERSION, error_response, success_response,
};
use crate::mcp::tools::{call_tool, list_mcp_tools};

/// 运行 stdio MCP 主循环（NDJSON JSON-RPC）。
///
/// 日志必须走 stderr，禁止污染 stdout 帧。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<()>`：stdin 结束后 Ok；致命 IO 错误 Err
pub async fn run_stdio_server() -> MeloResult<()> {
    // tracing 仅 stderr，避免破坏 MCP 帧
    let _ = tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();

    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = line.map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let request: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(req) => req,
            Err(err) => {
                warn!(error = %err, "invalid json-rpc line");
                write_response(
                    &mut stdout,
                    &error_response(JsonRpcId::Null, -32700, format!("parse error: {err}"), None),
                )?;
                continue;
            }
        };

        // notification：无 id 不回包
        if request.id.is_none() {
            handle_notification(&request.method, request.params.as_ref()).await;
            continue;
        }

        let id = request.id.clone().unwrap_or(JsonRpcId::Null);
        let response = match handle_request(&request.method, request.params.as_ref()).await {
            Ok(result) => success_response(id, result),
            Err(err) => err.into_response(id),
        };
        write_response(&mut stdout, &response)?;
    }

    Ok(())
}

/// 处理无 id 的 notification。
///
/// # 参数
/// - `method`：方法名
/// - `params`：可选参数
///
/// # 返回值
/// - 无
async fn handle_notification(method: &str, _params: Option<&Value>) {
    match method {
        "notifications/initialized" | "initialized" => {
            debug!("client initialized");
        }
        other => {
            debug!(method = other, "ignored notification");
        }
    }
}

/// 处理请求方法。
///
/// # 参数
/// - `method`：方法名
/// - `params`：可选参数
///
/// # 返回值
/// - `Result<Value, RpcFailure>`：成功结果或 JSON-RPC 错误
async fn handle_request(method: &str, params: Option<&Value>) -> Result<Value, RpcFailure> {
    match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {
                "tools": {
                    "listChanged": false
                }
            },
            "serverInfo": {
                "name": "melo-mcp",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": "Melo daemon control via tools catalog. Prefer tools that set starts_server_audio=false when you only need to change current index (queue.select / player.skip_*)."
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": list_mcp_tools() })),
        "tools/call" => {
            let params = params.ok_or_else(|| RpcFailure::invalid_params("missing params"))?;
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| RpcFailure::invalid_params("missing tool name"))?;
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let result = call_tool(name, arguments).await;
            Ok(result)
        }
        // 一期仅 tools；resources/prompts 返回空列表以便宿主探测
        "resources/list" => Ok(json!({ "resources": [] })),
        "prompts/list" => Ok(json!({ "prompts": [] })),
        other => Err(RpcFailure::method_not_found(other)),
    }
}

/// 写出一行 JSON-RPC 响应到 stdout 并 flush。
///
/// # 参数
/// - `stdout`：标准输出
/// - `response`：响应体
///
/// # 返回值
/// - `MeloResult<()>`：IO 结果
fn write_response(stdout: &mut impl Write, response: &JsonRpcResponse) -> MeloResult<()> {
    serde_json::to_writer(&mut *stdout, response)
        .map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
    writeln!(stdout).map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
    stdout
        .flush()
        .map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
    Ok(())
}

/// 内部 JSON-RPC 失败。
struct RpcFailure {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl RpcFailure {
    /// 方法不存在。
    ///
    /// # 参数
    /// - `method`：方法名
    ///
    /// # 返回值
    /// - `Self`
    fn method_not_found(method: &str) -> Self {
        Self {
            code: -32601,
            message: format!("Method not found: {method}"),
            data: None,
        }
    }

    /// 参数非法。
    ///
    /// # 参数
    /// - `message`：说明
    ///
    /// # 返回值
    /// - `Self`
    fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
            data: None,
        }
    }

    /// 转为 JSON-RPC 错误响应。
    ///
    /// # 参数
    /// - `self`：失败
    /// - `id`：请求 id
    ///
    /// # 返回值
    /// - `JsonRpcResponse`
    fn into_response(self, id: JsonRpcId) -> JsonRpcResponse {
        error_response(id, self.code, self.message, self.data)
    }
}

#[cfg(test)]
mod tests;
