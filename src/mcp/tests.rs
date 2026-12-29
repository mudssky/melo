use super::{MeloMcpServer, V2_MCP_TOOL_NAMES};
use rmcp::ServerHandler;

#[test]
fn rmcp_server_exposes_exact_ten_cohesive_v2_tools() {
    let server = MeloMcpServer::new();
    let tools = server.registered_tools();
    assert_eq!(tools.len(), 10, "v2 MCP 工具面应收敛为精确 10 个高内聚工具");

    let names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    for expected in V2_MCP_TOOL_NAMES {
        assert!(
            names.contains(expected),
            "missing expected v2 MCP tool `{expected}` in {names:?}"
        );
    }

    // 校验 ServerInfo 声明了 tools 能力且包含静默切曲指引
    let info = server.get_info();
    assert_eq!(info.server_info.name, "melo-mcp");
    assert!(info.capabilities.tools.is_some());
    assert!(
        info.instructions
            .as_deref()
            .unwrap_or_default()
            .contains("starts_server_audio=false")
    );
}

#[test]
fn in_process_mcp_server_matches_stdio_tool_surface_and_default_enabled() {
    let settings = crate::core::config::settings::Settings::default();
    assert!(
        settings.mcp.http_enabled,
        "[mcp] http_enabled 默认应开启，便于 daemon 启动后直接被远程客户端/MCPHub 接入"
    );

    let stdio_names: Vec<String> = MeloMcpServer::new()
        .registered_tools()
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    let in_process = MeloMcpServer::with_client(crate::cli::client::ApiClient::in_process(
        axum::Router::new(),
    ));
    let http_names: Vec<String> = in_process
        .registered_tools()
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    assert_eq!(stdio_names, http_names);
}
