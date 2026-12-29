# Melo v2 代码简化、废弃配置清理、热点模块拆分与规范同步

## Goal

按 `code-simplifier` 提案确认的全部条目（SAFE-1..5 + SUGGEST-1..6），在保持 HTTP/WS/CLI/MCP 外部行为与 OpenAPI 契约零漂移的前提下，收敛重复逻辑与错误处理、清理 v1 遗留配置和死字段、按职责拆分前后端热点大文件，并同步更新 `.trellis/spec/` 过时规范文档。

## Checklist

- [x] **SAFE-1**：封面 ETag 兜底哈希复用 `cover_cache::sha1_hex`，移除重复 SHA-1 hex 实现
- [x] **SAFE-2**：移除 `start_scan_job` 中冗余的 409 错误映射闭包，统一走 `ApiError::from`
- [x] **SAFE-3**：为 `ApiError` 新增 `pub(crate) fn not_found` 与 `library_root_not_found:` 映射，收敛 `src/api/` 重复 404 构造
- [x] **SAFE-4**：`src/daemon/auth.rs` 复用 `reqwest::Url::query_pairs()` 替换手写 `percent_decode_query_component`
- [x] **SAFE-5**：修正 `LibraryService` / `AppState` 中过时的 Wasm 插件注释
- [x] **SUGGEST-1**：清理 `TuiSettings` 中 3 个未使用的 v1 `ratatui` 字段（`mouse_enabled`、`lyrics_resume_delay_ms`、`keymap`）与 `TuiBindingSpec`，同步清理 `config.example.toml` 及旧单测
- [x] **SUGGEST-2**：移除 `LibraryService` 未使用的 `plugins` 字段与 `with_plugins` 方法
- [x] **SUGGEST-3**：拆分 `src/api/library.rs`（1,320 行）为 `src/api/library/{mod.rs, roots.rs, artwork.rs}`（保持公开符号路径与 OpenAPI 零变更）
- [x] **SUGGEST-4**：将 `src/cli/run.rs` 中的 daemon 运行主循环与自动扫描调度迁至 `src/daemon/serve.rs`
- [x] **SUGGEST-5**：拆分 `apps/web/src/features/library/LibraryRootsPanel.tsx`（756 行），抽离 `ScanProgressBanner.tsx` 与 `ServerDirBrowser.tsx`
- [x] **SUGGEST-6**：同步更新 `.trellis/spec/{backend,frontend}/*.md` 中过时的 SeaORM / ratatui / libmpv 描述
- [x] 全量验证通过：`pnpm format:rs`、`pnpm format:ts`、`pnpm web:build`、`pnpm qa`、`cargo deny check`

## Verification

- 基线：`62fb228` 已验证 `pnpm qa` + `cargo deny check` 全绿
- 复跑：`pnpm web:build && pnpm qa && cargo deny check`
