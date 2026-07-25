# API 文档与响应封装

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

HTTP API 统一 `code/msg/data` 响应壳，并提供 OpenAPI/Swagger 文档入口。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-11-melo-api-docs-and-response-envelope-design.md`

### Plans
- `docs/superpowers/plans/2026-04-11-melo-api-docs-and-response-envelope.md`


## 范围


- `ApiResponse` 统一封装
- OpenAPI JSON + Swagger UI
- CLI 客户端解包 envelope


## 验收 / 完成证据


- 代码：`src/api/response.rs`、`src/api/docs.rs`、`src/daemon/server.rs`、`src/cli/client.rs`
- 测试：`tests/api_server.rs`（`openapi_json_endpoint_is_available`）
- 提交：`feat(api): 添加API文档与统一响应封装`


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
