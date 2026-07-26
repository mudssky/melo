//! MCP JSON-RPC 最小类型（stdio NDJSON）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 与主流宿主兼容的协议版本字符串。
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// JSON-RPC id（数字或字符串或 null）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JsonRpcId {
    /// 数字 id。
    Number(i64),
    /// 字符串 id。
    String(String),
    /// null id。
    Null,
}

/// 入站 JSON-RPC 请求 / notification。
#[derive(Debug, Clone, Deserialize)]
pub struct JsonRpcRequest {
    /// 固定 `2.0`。
    #[serde(default = "default_jsonrpc")]
    pub jsonrpc: String,
    /// 请求 id；notification 缺省。
    #[serde(default)]
    pub id: Option<JsonRpcId>,
    /// 方法名。
    pub method: String,
    /// 可选参数对象。
    #[serde(default)]
    pub params: Option<Value>,
}

/// 出站 JSON-RPC 响应。
#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcResponse {
    /// 固定 `2.0`。
    pub jsonrpc: &'static str,
    /// 关联 id。
    pub id: JsonRpcId,
    /// 成功结果。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// 错误对象。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

/// JSON-RPC 错误对象。
#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcError {
    /// 错误码。
    pub code: i64,
    /// 消息。
    pub message: String,
    /// 可选附加数据。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// 默认 jsonrpc 字段。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：`2.0`
fn default_jsonrpc() -> String {
    "2.0".to_string()
}

/// 构造成功响应。
///
/// # 参数
/// - `id`：请求 id
/// - `result`：结果 JSON
///
/// # 返回值
/// - `JsonRpcResponse`
pub fn success_response(id: JsonRpcId, result: Value) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: Some(result),
        error: None,
    }
}

/// 构造错误响应。
///
/// # 参数
/// - `id`：请求 id
/// - `code`：错误码
/// - `message`：消息
/// - `data`：可选数据
///
/// # 返回值
/// - `JsonRpcResponse`
pub fn error_response(
    id: JsonRpcId,
    code: i64,
    message: impl Into<String>,
    data: Option<Value>,
) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result: None,
        error: Some(JsonRpcError {
            code,
            message: message.into(),
            data,
        }),
    }
}
