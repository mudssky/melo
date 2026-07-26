use super::protocol::{JsonRpcId, success_response};
use super::tools::{MCP_TOOL_ALLOWLIST, allowlist_missing_from_catalog, list_mcp_tools};

#[test]
fn allowlist_is_subset_of_catalog() {
    let missing = allowlist_missing_from_catalog();
    assert!(
        missing.is_empty(),
        "MCP allowlist names missing from tools_catalog: {missing:?}"
    );
}

#[test]
fn mcp_exposes_at_least_five_main_path_tools() {
    let tools = list_mcp_tools();
    assert!(tools.len() >= 5, "expected ≥5 tools, got {}", tools.len());
    assert!(tools.iter().any(|t| t.name == "status"));
    assert!(tools.iter().any(|t| t.name == "bootstrap"));
    assert!(tools.iter().any(|t| t.name == "queue.select"));
}

#[test]
fn queue_select_description_marks_no_server_audio() {
    let tools = list_mcp_tools();
    let select = tools
        .iter()
        .find(|t| t.name == "queue.select")
        .expect("queue.select");
    assert!(
        select.description.contains("starts_server_audio=false"),
        "description={}",
        select.description
    );
}

#[test]
fn next_description_marks_server_audio() {
    let tools = list_mcp_tools();
    let next = tools.iter().find(|t| t.name == "next").expect("next");
    assert!(next.description.contains("starts_server_audio=true"));
}

#[test]
fn allowlist_len_matches_descriptors() {
    assert_eq!(list_mcp_tools().len(), MCP_TOOL_ALLOWLIST.len());
}

#[test]
fn success_response_serializes_jsonrpc() {
    let resp = success_response(JsonRpcId::Number(1), serde_json::json!({"ok": true}));
    let text = serde_json::to_string(&resp).unwrap();
    assert!(text.contains("\"jsonrpc\":\"2.0\""));
    assert!(text.contains("\"id\":1"));
}
