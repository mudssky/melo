# CLI 播放语义对齐 select/skip

## 状态
**planning · Wave A1 · P1**

## 目标
CLI 暴露与 Web local 一致的「改 current 但不出声」命令，避免 Agent 只能调会抢扬声器的 next/play。

## In scope
- CLI：`queue select <index>` → `POST /api/queue/select`
- CLI：`player skip-next` / `player skip-prev`（或顶层别名，design 定）→ 对应 API
- ApiClient 方法补齐
- 输出走 A0 契约
- catalog 条目更新 `starts_server_audio=false`
- 集成测：调用后 snapshot 变、不依赖 mpv 出声断言（契约层）

## Out of scope
- 改 domain 默认语义
- Web UI

## 依赖
- A0 machine-contract（输出）
- HTTP API 已存在（c02b5fd）

## 语义表
| 动作 | 改 queue | 改 current | 出声 |
|---|---|---|---|
| queue select | 否 | 是 | 否 |
| player skip-next/prev | 索引 | 是 | 否 |

## 验收
- [ ] CLI 可 select/skip 且 JSON 含新 current
- [ ] OpenAPI 已有则不重复改语义；CLI 测绿
- [ ] tools catalog 字段正确
