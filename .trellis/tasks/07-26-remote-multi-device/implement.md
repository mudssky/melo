# 实施地图：远端多设备

## 顺序
1. `daemon-auth` → `web-auth-client`（硬依赖）
2. `remote-deploy-hardening`（可与 1 后半并行）
3. `multi-client-playback-session`（建议 auth 后，便于标识 client）
4. `server-output-mutex` ∥ `device-presence`
5. `mobile-web-layout` ∥ `service-discovery-mdns` ∥ `stream-resilience-bandwidth`
6. `guest-permission-tiers` → `share-link-readonly`

## 文件归属（默认）
| 区域 | 任务 |
|---|---|
| `src/daemon/**` auth 中间件、bind | daemon-auth / remote-deploy |
| `src/core/config/settings*` | auth、cors、bind 配置 |
| `src/domain/player/**` 会话/锁 | multi-client / mutex |
| `apps/web` client、设置、移动样式 | web-auth / mobile / stream UI |
| `docs/` 部署 | remote-deploy-hardening |
| OpenAPI | 各任务自改 + api-contract-ci |

## 验证总闸
- 双设备手工：两浏览器 local 互不踩队列（Remote+）
- 无 token 访问非 loopback → 拒
- `pnpm qa` + 鉴权相关集成测
