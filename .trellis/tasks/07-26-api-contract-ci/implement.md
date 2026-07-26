# 实施：API 契约门禁

## 步骤
1. [x] `pnpm docs:api && pnpm docs:api:check`，记录失败。
2. [x] 补 `docs.rs` 路径与 schema（skip/select 已在；补 bootstrap/sources/tracks/runtime）。
3. [x] 改 `package.json` scripts：`qa` = `qa:code` + `docs:api:check`。
4. [x] 文档：AGENTS / README / quality-guidelines。
5. [x] 再生 `docs/openapi/melo.openapi.json`（60 paths）。

## 文件
- `package.json`（`qa:code` / `qa` / `verify`）
- `src/api/docs.rs`
- `src/api/bootstrap.rs` / `source.rs` / `track.rs` / `ws.rs`
- `src/core/model/{playback_mode,playback_runtime,track_content}.rs`（ToSchema）
- `docs/openapi/melo.openapi.json`
- `scripts/api-docs/check-openapi.cjs`（未改逻辑）
- `AGENTS.md` / `README.md` / `.trellis/spec/backend/quality-guidelines.md`

## 完成定义
冷克隆按文档跑 `pnpm docs:api:check` 必过；合并播放 API 时 check 会拦漏登。

## Implementation notes (2026-07-26)

### 登记补齐
- `/api/bootstrap`
- `/api/sources`、`/api/sources/tracks`
- `/api/tracks/content`、`/api/tracks/refresh`
- `/api/ws/playback/runtime`
- 确认 `/api/player/skip-next|skip-prev`、`/api/queue/select` 已在 OpenAPI

### 门禁
- `pnpm qa` → `qa:code && docs:api:check`
- `pnpm verify` ≡ `pnpm qa`

### 验证
- `pnpm docs:api:check` 绿
- openapi 共 60 条 path
