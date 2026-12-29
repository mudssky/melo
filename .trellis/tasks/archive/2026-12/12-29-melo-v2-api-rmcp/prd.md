# v2 HTTP/WS API 契约与官方 rmcp 工具面重构

## Goal

收口 v2 daemon HTTP/WebSocket API 与 `utoipa` OpenAPI 导出，落地个人极简鉴权（本机免登 + 远端单 Bearer Token），并使用官方 `rmcp` SDK 替换手写 MCP JSON-RPC，按 `agent-surface-design` 收敛为 ~10 个高内聚工具。

## Key Decisions

- **鉴权边界**：本机 `127.0.0.1` / loopback 访问默认免登；非本机/远端访问统一使用单一 Bearer Token（支持环境变量与配置注入），彻底移除多角色与分享主体鉴权逻辑。
- **API 与实时通道**：HTTP REST 负责曲库检索、歌单、插件动作（搜歌/刮削/一键入库）、音频输出模式与设备切换；WebSocket 推送播放状态、队列变更、任务进度与可选轻量电平/频谱订阅。
- **官方 `rmcp` 工具面**：删除手写 `src/mcp/protocol.rs`，基于 `rmcp` 收敛为 ~10 个高内聚意图工具（曲库检索、播控与队列管理、歌单维护、触发插件搜歌/刮削并写回内嵌标签、当前播放与设备状态查询），不按 REST 1:1 铺平。

## Checklist

- [x] 清理已移除模块的废弃 API 路由，收口 v2 HTTP/WS 契约（含音频输出设备/独占模式、内嵌标签编辑、插件搜歌与一键入库接口）
- [x] 更新 `utoipa` 注解并重新导出 `docs/openapi/melo.openapi.json`，保证 `pnpm docs:api:check` 零漂移
- [x] 使用官方 `rmcp` 替换手写 MCP JSON-RPC，交付 ~10 个高内聚工具并补齐 smoke/契约测试
- [x] 校验本机免登与远端单 Bearer Token 鉴权边界（HTTP + WS）
- [x] `pnpm qa` 全部通过
