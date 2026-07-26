# Notes · guest-permission-tiers

## 交付
- `AuthSettings.listener_token` + env `MELO_LISTENER_TOKEN`；旧 `token` = admin
- `AuthRole` / `AuthPrincipal`；中间件注入 + `authz::requires_admin` 表
- 403 `code=1403` `msg=forbidden`；未认证仍 401 `1401`
- `GET /api/system/me` → `{ role, auth_enabled }`
- Web：设置页角色徽章；listener 隐藏 ConfigReadonly
- 测试：`daemon::auth*`、`daemon::authz*`、`tests/authz_roles.rs`、`tests/auth_api.rs`

## 授权表（服务端）
admin only: library scan/organize, playlists create/delete/rename/add/remove/sync, system shutdown
listener: 库读/stream/播放/queue/player/output、playlist list/show/load/play

## 未做
- principals 数组配置形态（双字段更小）
- 浏览器侧扫库按钮（Web 本无写入口，仅 CLI hint）
