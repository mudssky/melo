//! MCP 工具注册与 ApiClient 调用（catalog 同构，无第二业务层）。

use serde::Serialize;
use serde_json::{Value, json};

use crate::cli::client::ApiClient;
use crate::cli::observe::{ObservedDaemon, observe_read_only_daemon, print_unavailable_and_error};
use crate::cli::output::classify_error;
use crate::cli::tasks_wait::{WaitDecision, decide_wait_outcome, is_matching_task};
use crate::cli::tools_catalog::{ArgSpec, ToolSpec, all_tools, find_tool};
use crate::core::error::{MeloError, MeloResult};

/// 一期 MCP 暴露的 catalog 工具名 allowlist（点分路径，与 tools_catalog 同构）。
pub const MCP_TOOL_ALLOWLIST: &[&str] = &[
    "status",
    "play",
    "pause",
    "toggle",
    "next",
    "prev",
    "stop",
    "bootstrap",
    "track.content",
    "queue.show",
    "queue.add",
    "queue.select",
    "player.skip_next",
    "player.skip_prev",
    "library.scan",
    "library.list",
    "library.search",
    "library.show",
    "library.stats",
    "playlist.list",
    "playlist.load",
    "playlist.preview",
    "tasks.show",
    "tasks.wait",
];

/// MCP tools/list 条目。
#[derive(Debug, Clone, Serialize)]
pub struct McpToolDescriptor {
    /// 工具名（与 catalog `name` 同构）。
    pub name: String,
    /// 含出声语义的说明。
    pub description: String,
    /// JSON Schema object。
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
}

/// 返回一期 MCP 工具描述列表。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<McpToolDescriptor>`：≥5 主路径工具
pub fn list_mcp_tools() -> Vec<McpToolDescriptor> {
    MCP_TOOL_ALLOWLIST
        .iter()
        .filter_map(|name| find_tool(name).map(tool_spec_to_mcp))
        .collect()
}

/// 将 catalog ToolSpec 转为 MCP descriptor。
///
/// # 参数
/// - `spec`：catalog 条目
///
/// # 返回值
/// - `McpToolDescriptor`
fn tool_spec_to_mcp(spec: ToolSpec) -> McpToolDescriptor {
    let audio = if spec.starts_server_audio {
        "starts_server_audio=true (will play audio on daemon)"
    } else {
        "starts_server_audio=false (silent; no server audio start)"
    };
    let danger = format!("{:?}", spec.danger_level).to_ascii_lowercase();
    let description = format!(
        "{}. CLI: `{}`. {}; danger_level={}; needs_daemon={}.",
        spec.summary, spec.cli, audio, danger, spec.needs_daemon
    );
    McpToolDescriptor {
        name: spec.name,
        description,
        input_schema: args_to_json_schema(&spec.args),
    }
}

/// ArgSpec 列表 → 最小 JSON Schema object。
///
/// # 参数
/// - `args`：参数描述
///
/// # 返回值
/// - `Value`：inputSchema
fn args_to_json_schema(args: &[ArgSpec]) -> Value {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for arg in args {
        let json_type = map_arg_type(&arg.type_name);
        let mut prop = serde_json::Map::new();
        prop.insert("type".into(), json!(json_type));
        if let Some(summary) = &arg.summary {
            prop.insert("description".into(), json!(summary));
        }
        properties.insert(arg.name.clone(), Value::Object(prop));
        if arg.required {
            required.push(arg.name.clone());
        }
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": true
    })
}

/// 简化类型标签 → JSON Schema type。
///
/// # 参数
/// - `type_name`：catalog 类型
///
/// # 返回值
/// - `&'static str`
fn map_arg_type(type_name: &str) -> &'static str {
    match type_name {
        "i64" | "u64" | "usize" | "u32" | "u8" | "f64" => "number",
        "bool" => "boolean",
        "i64[]" | "string[]" => "array",
        _ => "string",
    }
}

/// 调用指定 MCP 工具，返回 MCP `tools/call` result 对象。
///
/// # 参数
/// - `name`：catalog/MCP 工具名
/// - `arguments`：参数对象
///
/// # 返回值
/// - `Value`：`{ content, isError }`
pub async fn call_tool(name: &str, arguments: Value) -> Value {
    if !MCP_TOOL_ALLOWLIST.contains(&name) {
        return tool_error_envelope(
            "usage",
            0,
            format!("unknown or non-exposed tool: {name}"),
            "call tools/list and use allowlisted names from tools_catalog",
        );
    }
    // 确保 catalog 有定义（防 allowlist 漂移）
    if find_tool(name).is_none() {
        return tool_error_envelope(
            "internal",
            0,
            format!("tool missing from catalog: {name}"),
            "sync MCP allowlist with tools_catalog",
        );
    }

    match dispatch_tool(name, &arguments).await {
        Ok(value) => tool_success(value),
        Err(err) => {
            let (envelope, _exit) = classify_error(&err);
            tool_error_envelope(
                &envelope.code,
                envelope.api_code,
                envelope.message,
                envelope.hint,
            )
        }
    }
}

/// 成功 tool result。
///
/// # 参数
/// - `value`：业务 JSON
///
/// # 返回值
/// - `Value`
fn tool_success(value: Value) -> Value {
    let text = serde_json::to_string(&json!({ "ok": true, "data": value }))
        .unwrap_or_else(|_| "{\"ok\":true}".to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

/// 失败 tool result（A0 字段进 text）。
///
/// # 参数
/// - `code`：错误码
/// - `api_code`：API 码
/// - `message`：消息
/// - `hint`：提示
///
/// # 返回值
/// - `Value`
fn tool_error_envelope(
    code: &str,
    api_code: i64,
    message: impl Into<String>,
    hint: impl Into<String>,
) -> Value {
    let body = json!({
        "ok": false,
        "code": code,
        "api_code": api_code,
        "message": message.into(),
        "hint": hint.into(),
    });
    let text = serde_json::to_string(&body).unwrap_or_else(|_| {
        "{\"ok\":false,\"code\":\"internal\",\"message\":\"encode failed\"}".to_string()
    });
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": true
    })
}

/// 解析到 daemon 客户端（只连已有，不擅自 start）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<ApiClient>`
async fn require_client() -> MeloResult<ApiClient> {
    match observe_read_only_daemon().await? {
        ObservedDaemon::Running { client, .. } => Ok(client),
        ObservedDaemon::Unavailable { reason, hint } => {
            Err(print_unavailable_and_error(&reason, &hint))
        }
    }
}

/// 按工具名分发到 ApiClient。
///
/// # 参数
/// - `name`：工具名
/// - `args`：参数
///
/// # 返回值
/// - `MeloResult<Value>`：业务数据 JSON
async fn dispatch_tool(name: &str, args: &Value) -> MeloResult<Value> {
    let client = require_client().await?;
    match name {
        "status" | "queue.show" => to_value(client.status().await?),
        "play" => to_value(client.post_json("/api/player/play").await?),
        "pause" => to_value(client.post_json("/api/player/pause").await?),
        "toggle" => to_value(client.post_json("/api/player/toggle").await?),
        "next" => to_value(client.post_json("/api/player/next").await?),
        "prev" => to_value(client.post_json("/api/player/prev").await?),
        "stop" => to_value(client.post_json("/api/player/stop").await?),
        "bootstrap" => to_value(client.bootstrap().await?),
        "track.content" => {
            let song_id = require_i64(args, "song_id")?;
            to_value(client.track_content(song_id).await?)
        }
        "queue.select" => {
            let index = require_usize(args, "index")?;
            to_value(client.queue_select(index).await?)
        }
        "queue.add" => {
            let song_ids = require_i64_array(args, "song_ids")?;
            if song_ids.is_empty() {
                return Err(MeloError::Message(
                    "queue add requires at least one song id".to_string(),
                ));
            }
            let settings = crate::core::config::settings::Settings::load()?;
            let items = crate::domain::library::service::LibraryService::with_lofty(settings)
                .queue_items_for_song_ids(&song_ids)
                .await?;
            to_value(
                client
                    .post_json_with_body("/api/queue/add", json!({ "items": items }))
                    .await?,
            )
        }
        "player.skip_next" => to_value(client.skip_next().await?),
        "player.skip_prev" => to_value(client.skip_prev().await?),
        "library.scan" => {
            let path = require_string(args, "path")?;
            client
                .post_json_data::<Value>("/api/library/scan", json!({ "path": path }))
                .await
        }
        "library.list" => {
            let mut path = "/api/library/songs".to_string();
            append_optional_query(&mut path, "limit", args.get("limit"));
            append_optional_query(&mut path, "offset", args.get("offset"));
            client.get_json::<Value>(&path).await
        }
        "library.search" => {
            let query = require_string(args, "query")?;
            let path = format!("/api/library/search?query={}", urlencoding_minimal(&query));
            client.get_json::<Value>(&path).await
        }
        "library.show" => {
            let id = require_i64(args, "id").or_else(|_| require_i64(args, "song_id"))?;
            client
                .get_json::<Value>(&format!("/api/library/songs/{id}"))
                .await
        }
        "library.stats" => client.get_json::<Value>("/api/library/stats").await,
        "playlist.list" => client.get_json::<Value>("/api/playlists").await,
        "playlist.preview" => {
            let name = require_string(args, "name")?;
            to_value(client.playlist_preview(&name).await?)
        }
        "playlist.load" => {
            let name = require_string(args, "name")?;
            let mode = args
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("replace");
            let play = args.get("play").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut path = format!(
                "/api/playlists/{}/load?mode={}",
                urlencoding_minimal(&name),
                urlencoding_minimal(mode)
            );
            if play {
                path.push_str("&play=true");
            }
            client.post_json_data::<Value>(&path, json!({})).await
        }
        "tasks.show" => {
            let task = client.tasks_current().await?;
            Ok(json!({ "ok": true, "task": task }))
        }
        "tasks.wait" => wait_task(&client, args).await,
        other => Err(MeloError::Message(format!(
            "tool not implemented in mcp dispatch: {other}"
        ))),
    }
}

/// `tasks.wait`：复用 wait 判定，默认空闲成功。
///
/// # 参数
/// - `client`：API 客户端
/// - `args`：timeout_ms / interval_ms / task_id
///
/// # 返回值
/// - `MeloResult<Value>`
async fn wait_task(client: &ApiClient, args: &Value) -> MeloResult<Value> {
    let timeout_ms = args
        .get("timeout_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(120_000)
        .max(1);
    let interval_ms = args
        .get("interval_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(300)
        .max(1);
    let expected = args
        .get("task_id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let timeout = std::time::Duration::from_millis(timeout_ms);
    let interval = std::time::Duration::from_millis(interval_ms);
    let started = std::time::Instant::now();
    let mut saw_matching = false;

    loop {
        let task = client.tasks_current().await?;
        if is_matching_task(task.as_ref(), expected.as_deref()) {
            saw_matching = true;
        }
        match decide_wait_outcome(task.as_ref(), expected.as_deref(), saw_matching) {
            WaitDecision::Continue => {}
            WaitDecision::SuccessIdle => {
                return Ok(json!({ "ok": true, "task": null, "reason": "idle" }));
            }
            WaitDecision::Success { task } => {
                return Ok(json!({ "ok": true, "task": task }));
            }
            WaitDecision::Failed { message } => {
                return Err(MeloError::Message(format!("runtime_task_failed:{message}")));
            }
            WaitDecision::MismatchedTask { expected, actual } => {
                return Err(MeloError::Message(format!(
                    "api_error:1:task_id_mismatch:expected={expected}:actual={actual}"
                )));
            }
        }
        if started.elapsed() >= timeout {
            return Err(MeloError::Message(format!(
                "timeout:runtime_task_wait:timeout_ms={timeout_ms}"
            )));
        }
        tokio::time::sleep(interval).await;
    }
}

/// 序列化业务值为 JSON。
///
/// # 参数
/// - `value`：可序列化值
///
/// # 返回值
/// - `MeloResult<Value>`
fn to_value<T: Serialize>(value: T) -> MeloResult<Value> {
    serde_json::to_value(value).map_err(|err| MeloError::Message(err.to_string()))
}

/// 读取必填字符串参数。
///
/// # 参数
/// - `args`：参数对象
/// - `key`：键
///
/// # 返回值
/// - `MeloResult<String>`
fn require_string(args: &Value, key: &str) -> MeloResult<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| MeloError::Message(format!("missing_{key}")))
}

/// 读取必填 i64 参数。
///
/// # 参数
/// - `args`：参数对象
/// - `key`：键
///
/// # 返回值
/// - `MeloResult<i64>`
fn require_i64(args: &Value, key: &str) -> MeloResult<i64> {
    let v = args
        .get(key)
        .ok_or_else(|| MeloError::Message(format!("missing_{key}")))?;
    if let Some(n) = v.as_i64() {
        return Ok(n);
    }
    if let Some(s) = v.as_str() {
        return s
            .parse()
            .map_err(|_| MeloError::Message(format!("invalid_{key}")));
    }
    Err(MeloError::Message(format!("invalid_{key}")))
}

/// 读取必填 usize 参数。
///
/// # 参数
/// - `args`：参数对象
/// - `key`：键
///
/// # 返回值
/// - `MeloResult<usize>`
fn require_usize(args: &Value, key: &str) -> MeloResult<usize> {
    let n = require_i64(args, key)?;
    if n < 0 {
        return Err(MeloError::Message(format!("invalid_{key}")));
    }
    Ok(n as usize)
}

/// 读取 i64 数组参数。
///
/// # 参数
/// - `args`：参数对象
/// - `key`：键
///
/// # 返回值
/// - `MeloResult<Vec<i64>>`
fn require_i64_array(args: &Value, key: &str) -> MeloResult<Vec<i64>> {
    let v = args
        .get(key)
        .ok_or_else(|| MeloError::Message(format!("missing_{key}")))?;
    if let Some(arr) = v.as_array() {
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let n = item
                .as_i64()
                .or_else(|| item.as_str().and_then(|s| s.parse().ok()))
                .ok_or_else(|| MeloError::Message(format!("invalid_{key}")))?;
            out.push(n);
        }
        return Ok(out);
    }
    // 兼容单值
    if let Ok(n) = require_i64(args, key) {
        return Ok(vec![n]);
    }
    Err(MeloError::Message(format!("invalid_{key}")))
}

/// 可选 query 拼接到 path。
///
/// # 参数
/// - `path`：路径缓冲
/// - `key`：query 键
/// - `value`：可选 JSON 值
///
/// # 返回值
/// - 无
fn append_optional_query(path: &mut String, key: &str, value: Option<&Value>) {
    let Some(value) = value else {
        return;
    };
    let text = if let Some(n) = value.as_u64() {
        n.to_string()
    } else if let Some(n) = value.as_i64() {
        n.to_string()
    } else if let Some(s) = value.as_str() {
        s.to_string()
    } else {
        return;
    };
    if path.contains('?') {
        path.push('&');
    } else {
        path.push('?');
    }
    path.push_str(key);
    path.push('=');
    path.push_str(&text);
}

/// 极简 URL path/query 编码（字母数字与少量安全字符原样）。
///
/// # 参数
/// - `raw`：原始字符串
///
/// # 返回值
/// - `String`：编码结果
fn urlencoding_minimal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// 供单测：allowlist 条目均在 catalog 中。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Vec<String>`：缺失名
pub fn allowlist_missing_from_catalog() -> Vec<String> {
    let catalog: std::collections::HashSet<_> = all_tools().into_iter().map(|t| t.name).collect();
    MCP_TOOL_ALLOWLIST
        .iter()
        .filter(|name| !catalog.contains(**name))
        .map(|s| (*s).to_string())
        .collect()
}
