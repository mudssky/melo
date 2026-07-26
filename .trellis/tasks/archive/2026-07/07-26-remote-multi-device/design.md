# 设计：远端多设备跨任务契约

## 1. 信任边界
- **唯一写库进程**：melo daemon
- 客户端永不直连 SQLite
- 非 loopback 绑定 **必须** 启用鉴权（硬规则，INSECURE 仅 loopback）

## 2. 鉴权契约（daemon-auth / web-auth）
- 机制优先：**静态 Bearer token**（配置文件/env）；可选密码换短期 token（二期）
- HTTP：`Authorization: Bearer <token>`
- WS：连接 query 或首帧 auth（design 子任务定一种，全仓统一）
- 失败：`401` + envelope `code` 稳定；Web 进设置引导
- OpenAPI 与 `docs:api:check` 同步（配合 iteration 的 api-contract-ci）

## 3. 双播放域
| 域 | 权威 | 队列 |
|---|---|---|
| **Server output** | 全局 `PlayerService` / snapshot | 全局一份 |
| **Client local** | 浏览器 HTMLAudio + 可选 per-client queue | `client_id` 隔离 |

- `client_id`：Web 生成 UUID，localStorage 持久；请求头如 `X-Melo-Client-Id`
- local 点播默认写 **client session**，不污染全局服务器队列（除非用户显式「推到音箱」）
- 兼容迁移：无 client 头时保持今日全局行为（文档标明 deprecated for multi-device）

## 4. 服务器出声互斥
- 锁：`output_controller_client_id` + 租约心跳
- 抢权：显式「接管」API；或配置 allow_steal
- 无锁客户端调用 play/next（出声）→ `409` 或明确错误码

## 5. 部署
- `server.bind` / CORS allowlist
- TLS：**反代终结**（Caddy），daemon 可内网明文
- 文档：局域网 vs 公网最小清单

## 6. 非目标
- 多写者 PG 集群
- 端到端加密同步
- 应用商店分发（见 desktop 任务）

## 7. 风险
| 风险 | 缓解 |
|---|---|
| 破坏现有无鉴权本地开发 | loopback 可关 auth 或 dev 默认 token |
| 全局队列与 client 队列混淆 | API 路径/字段显式命名 |
| WS 鉴权分叉 | 单一中间件 |
