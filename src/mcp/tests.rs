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
