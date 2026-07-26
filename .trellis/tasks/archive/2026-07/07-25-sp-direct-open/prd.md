# Direct Open 与临时歌单

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

支持 `melo <file|dir>` 直开、临时歌单生命周期、目录 prewarm + 后台扫描。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-11-melo-direct-open-and-ephemeral-playlists-design.md`
- `docs/superpowers/specs/2026-04-12-melo-direct-open-background-scan-and-runtime-templates-design.md`

### Plans
- `docs/superpowers/plans/2026-04-11-melo-direct-open-and-ephemeral-playlists.md`
- `docs/superpowers/plans/2026-04-12-melo-direct-open-background-scan-and-runtime-templates.md`


## 范围


- ephemeral playlist upsert/promote/cleanup
- direct-open API 与 daemon 自动拉起
- prewarm + background scan + RuntimeTask
- runtime templates


## 验收 / 完成证据


- 测试：`tests/ephemeral_playlists.rs`、`tests/direct_open_background_scan.rs`、`tests/config_loading.rs`、`tests/tui_home.rs`
- 代码：`RuntimeTaskStore`、`settings.open.prewarm_limit`、`playlists.ephemeral`


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
