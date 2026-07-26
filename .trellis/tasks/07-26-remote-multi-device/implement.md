# 实施地图：远端多设备

## 顺序
1. `daemon-auth` → `web-auth-client`（硬依赖）
2. `remote-deploy-hardening`（可与 1 后半并行；bind 硬规则以 auth 为准）
3. `multi-client-playback-session`（建议 auth 后，便于标识 client；划清全局 queue 边界）
4. `server-output-mutex` ∥ `device-presence`
5. `mobile-web-layout` ∥ `service-discovery-mdns` ∥ `stream-resilience-bandwidth`
6. `guest-permission-tiers` → `share-link-readonly`

## 文件归属（默认）
| 区域 | 任务 |
|---|---|
| `src/daemon/**` auth 中间件、bind、presence、authz | daemon-auth / deploy / presence / guest |
| `src/core/config/settings*` | auth、cors、bind、lock TTL、discovery |
| `src/domain/player/**` client session、output lock | multi-client / mutex |
| `src/domain/share/**` | share-link |
| `src/api/queue.rs` `player.rs` `library_stream.rs` | multi-client / mutex / stream |
| `apps/web` client、设置、移动、localAudio、share 壳 | web-auth / mobile / stream / share |
| `docs/deploy-remote.md` `docs/service-discovery.md` | remote-deploy / mdns |
| OpenAPI | 各任务自改 + iteration `api-contract-ci` |

## 跨任务契约速查
- 出声：skip/select 默认不出声；local 浏览器；remote 全局 + mutex
- `X-Melo-Client-Id` + `X-Melo-Playback-Target: client|server`
- Bearer + 非 loopback 强制 auth；health 匿名
- stream 可接受 query token（`<audio>` 限制）

## 验证总闸
- 双设备手工：两浏览器 local 互不踩队列（Remote+）
- 无 token 访问非 loopback 受保护 API → 拒；错误 bind 组合 → 起不来
- 实现阶段：`pnpm qa` + 鉴权/双 client 集成测（规划阶段不跑全仓）

## 规划完成标准（本加厚）
- [x] 11 子任务 design/implement 含步骤、文件、验证、完成定义、依赖
- [x] daemon-auth 写清 middleware 与 bind 校验
- [x] multi-client 写清与全局 queue 边界
- [x] relatedFiles 已回写
