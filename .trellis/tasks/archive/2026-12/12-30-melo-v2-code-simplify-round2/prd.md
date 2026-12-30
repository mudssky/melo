# 全仓第二轮代码简化、轮子替换与巨石文件拆分

## Goal

在保持功能、外部契约、数据格式与既有测试完全等价的前提下，针对自上次简化（`c4ba394`）以来全仓积累的重复逻辑、闲置依赖、配置路径漂移、手写解析轮子及前后端巨石文件，分 5 批执行保守而彻底的结构整理，为后续 `/code-review` 与缺陷修复铺平干净基线。

---

## Execution Plan（5 批增量落地，每批独立验证与提交）

### Batch 1｜闲置依赖清理 + 配置漂移修复 + 歌单 XML/CSV 成熟库替换

- 清理零引用依赖：`Cargo.toml` 移除 `crossterm`、`unicode-width`，将 `tokio/test-util` 移入 `[dev-dependencies]`；`apps/web/package.json` 移除 `@testing-library/user-event` 与本地冗余 `openapi-typescript`。
- 修复配置层路径归一化与重复解析：
  - `src/core/config/settings.rs` 补齐 `library.blobs.path` 相对配置目录归一化，修正 `plugins.import_target_dir` 注释；
  - `src/core/logging.rs` `resolve_log_file_path` 复用 `settings` 配置位置、删除死字段 `DaemonLogMirror.join`；
  - `src/cli/watch.rs` 复用 `api_token_from_env()`，删除零调用的 `ApiClient::from_env()`；
  - `config.example.toml` 对齐注释默认值并补齐 `library.sidecar_priority`、`player.default_mode`、`library.blobs.*`、`MELO_FONT_CATALOG_MIRROR` 等说明。
- 歌单轮子替换：`Cargo.toml` 引入纯 Rust 无 C 依赖 `quick-xml` 与 `csv`，替换 `src/domain/playlist/codec.rs` 中 ~353 行手写 XSPF XML 与 RFC 4180 CSV 解析逻辑（同时修复自闭合标签/CDATA/注释边界问题），保持 `ParsedPlaylist` 契约零变化。

### Batch 2｜Rust 后端 SAFE 收口（去重与复用已有依赖）

- 抽取轻量内部公共工具（如 `src/core/util.rs` 或对应域 helper）：图片格式嗅探复用 `image::guess_format`（收口 `sidecar.rs` / `cover_cache.rs` / `tag_writer.rs`）、百分号编码、SHA-256 hex、RFC3339 时间戳、`default_true`。
- 消除热点文件内部重复：
  - `fingerprint.rs` 合并重复 41 行 6 表 JOIN SQL；
  - `repository.rs` `list_songs`/`search_fts` 改用 `sqlx::query_as` + 复用 SELECT 列常量与 `db_error`；
  - `stats/mod.rs` 复用 19 列 `play_events` SELECT 常量与局部 `db_err`；
  - `landmark.rs` 合并同一函数内重复的 PCM 下混循环；
  - `api/library/mod.rs` 收敛 `LibrarySongSummary`/`LibraryAlbumItem` `From` 转换并复用 `state.library.repository()`。

### Batch 3｜Web 前端 SAFE 收口 + 已有基础设施对齐

- 公共工具收口至 `apps/web/src/lib/`：`formatBytes`、`getErrorMessage`、`clamp`、`readImageFileAsDataUrl`、`triggerBlobDownload`、`useRichSongLyrics`、`useHasMounted`、`useContainerInnerWidth`。
- 类型与死代码收敛：新增 `apps/web/src/types/window.d.ts` 消除 4 处 `window as unknown as`，放宽 `saveUserPreference` 参数类型；删除 `MotionPrimitives.tsx` 与 `desktop/bridge.ts` 5 个死导出；清理 `ImmersivePlayer.tsx` 残留直透别名；将 `SmartPlaylistBuilderModal.tsx` 15 层嵌套三元改查找表。
- 对齐已有基础设施：`AudioRecognizeModal.tsx` 复用 `ModalShell`、`VolumePopoverButton.tsx` 复用 `PopoverShell`、`LyricsTypographySection.tsx` 改用 `@tanstack/react-query`（消除切 Tab 重复请求 `/api/fonts`）。

### Batch 4｜Rust 后端 Top 6 巨石文件按职责拆分（`mod.rs` 零破坏重导出）

- `src/domain/library/fingerprint.rs` (3107 行) → `fingerprint/{mod,types,codec,matcher,store,resolve,manager}.rs`
- `src/domain/library/organize.rs` (2621 行) → `organize/{mod,types,template,planner,executor}.rs`
- `src/domain/library/tags.rs` (2002 行) → `tags/{mod,types,catalog,query_embed,modify}.rs`
- `src/domain/library/repository.rs` (2002 行) → `repository/{mod,models,upsert,browse,queries}.rs`
- `src/domain/library/transcode.rs` (1903 行) → `transcode/{mod,types,session,ffmpeg,cache}.rs`
- `src/domain/stats/mod.rs` (1853 行) → `stats/{mod,types,ingest,analytics,devices}.rs`

### Batch 5｜Web 前端 Top 6 巨石组件 + `api/client.ts` 按职责拆分（原入口零破坏重导出）

- `apps/web/src/api/client.ts` → barrel 重导出 `api/{types,core,media,endpoints}.ts`
- `SmartPlaylistBuilderModal.tsx`、`TagEditorDrawer.tsx`、`PlayerSkinDrawer.tsx`、`AlbumsAndPlaylistsView.tsx`、`DuplicatesWorkspacePanel.tsx`、`ImmersivePlayer.tsx` 按职责拆出清晰子模块/子组件。

---

## Non-Goals（本轮不顺手变更行为）

- `settings.rs` 中 3 个未接线字段（`player.volume`、`player.resume_after_restore`、`open.scan_current_dir`）因涉及运行时启动/播控行为变更，不在纯等价简化中擅自改动，留待单开需求确认。
- 审计顺带发现的并发/资源泄漏疑似隐患留待本轮简化验收后的独立 `/code-review` & 修复环节处理。

---

## Verification & Checklist

- [x] Batch 1：闲置依赖清理 + 配置漂移修复 + `quick-xml`/`csv` 替换歌单解析器 + 死代码清理，测试通过并本地提交（`97ede94`）
- [x] Batch 2：Rust 后端 SAFE 去重收口，Rust tests + clippy 通过并本地提交（`6631786`）
- [x] Batch 3：Web 前端 SAFE 去重 + `MotionPrimitives` 对齐，`pnpm qa:ts` 通过并本地提交（`b890181`）
- [x] Batch 4：Rust Top 6 巨石文件按职责拆分，`pnpm qa:rs` 全绿通过并本地提交（`4a60786`）
- [x] Batch 5：Web Top 6 巨石组件 + `api/client.ts` 拆分，全仓 `pnpm qa` + `pnpm --filter @melo/web build` 全绿通过并本地提交（`38cd12c`）

---

## Verification Evidence（2026-12-30）

- **工作树与分批提交**（分支 `refactor/code-simplify-round2`，worktree `/home/mudssky/.worktrees/melo-code-simplify-round2`，基于 `master` `4c0506c`）：
  1. `97ede94`：`refactor(deps,config,playlist): 清理闲置依赖与配置漂移并用 quick-xml/csv 替换手写歌单解析器`
  2. `6631786`：`refactor(rust): 收口后端公共工具、图片嗅探与热点重复 SQL/DTO 映射`
  3. `b890181`：`refactor(web): 收口前端公共工具、消除 window 类型逃逸并对齐 ModalShell`
  4. `4a60786`：`refactor(rust): 将后端 Top 6 巨石文件按职责拆分为清晰子模块`
  5. `38cd12c`：`refactor(web): 将 api/client.ts 与前端 Top 6 巨石组件按职责拆分`
- **终轮全仓门禁**：
  - `pnpm qa`：Biome format & lint（180 files）0 错误 0 警告、`tsc --noEmit` 通过、Vitest 根仓 25/25 + Web 114/114（34 files，含新增 `lib/format.test.ts`）通过、`cargo fmt --all --check` & `cargo clippy --all-targets --no-deps -- -D warnings` 0 警告、`cargo nextest` 568/568（含新增 `core::util::tests` 与 XSPF CDATA/注释/自闭合回归测试）全部通过、`pnpm docs:api:check` OpenAPI 一致性通过。
  - `pnpm --filter @melo/web build`：Vite 8 生产构建通过（2923 modules，711ms）。
