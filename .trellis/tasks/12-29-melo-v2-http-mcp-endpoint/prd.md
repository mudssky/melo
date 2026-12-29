# `melo daemon` 内置 Streamable HTTP `/mcp` 端点（远程 Agent / MCPHub 直连）

## Goal

在 `melo daemon` 的现有 Axum HTTP 服务上挂载原生 Streamable HTTP `/mcp` 端点，使 `melo` 服务端启动后即可直接被 MCPHub 及各类远程 MCP 客户端（Claude Code / Codex / Cursor 等）通过 URL 免安装接入，同时保留独立 `melo-mcp` stdio 入口供本机按需使用。

## 关键设计边界

1. **双形态共享一套薄转发层**：
   - `rmcp` 开启 Streamable HTTP Server transport，与既有 `melo-mcp` stdio 入口复用同一套 `MeloMcpServer` 工具面与领域规则（Core 持有所有业务校验与只读保护，不在 MCP 层复制逻辑）；
   - 保留 `melo-mcp` 独立 stdio 二进制，兼顾无需常驻端口的本地 Agent 场景。
2. **安全与鉴权复用**：
   - `/mcp` 复用 `melo daemon` 既有的鉴权中间件（`Authorization: Bearer <MELO_API_TOKEN>`，本机 loopback 按现有策略放行），不引入第二套凭据体系；
   - 提供配置开关（如 `[mcp] http_enabled = true`，默认随 daemon 启用或按需关闭）。
3. **工具分组与暴露边界**：
   - 服务端按既定 `V2_MCP_TOOL_NAMES` 如实提供工具与安全注解元数据，不在 `melo` 内部自建工具搜索或分组裁剪（统一交由 MCPHub 分组网关层管理）。

## Checklist（获批开工后实施）

- [x] 核对当前 `rmcp` 版本 Streamable HTTP Axum 集成特性并启用对应 Cargo feature
- [x] 在 `melo daemon` 路由中挂载 `/mcp` 端点，复用现有 Bearer Token 鉴权中间件与配置开关
- [x] 保持 stdio `melo-mcp` 与 HTTP `/mcp` 共享同一套 `MeloMcpServer` 工具注册与只读保护行为
- [x] 补齐集成测试（未鉴权拦截、合法 Token 列表工具与调用校验）并通过 `pnpm qa`
- [x] 补充 MCPHub / Claude Code HTTP MCP 接入配置示例（含 `melo-control` Skill 说明更新）
