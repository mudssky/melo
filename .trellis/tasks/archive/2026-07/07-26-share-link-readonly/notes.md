# Notes · share-link-readonly

## 交付
- 表 `share_links` + migration `m20260726_000007`
- `ShareService`：create（明文一次）/ list / revoke / find_valid_by_token（hash+过期+撤销）
- Auth：share Bearer → Listener + SharePrincipal；authz 表护写；playlist scope 路径收紧；stream 成员校验
- API：`POST/GET /api/shares`，`DELETE /api/shares/{id}`（admin）
- `GET /api/system/me` 增 `share_id` / `share_scope`
- 文档：`docs/share-links.md`（API-only；无完整 SPA 只读壳）
- 测试：domain share + `tests/share_links_api.rs`

## 未做
- Web `/share/:id` 精简壳与设置页管理 UI（文档可跟做 API）
- rate limit
