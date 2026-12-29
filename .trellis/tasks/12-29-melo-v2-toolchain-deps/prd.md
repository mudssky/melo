# 工程工具链、全量依赖升级与门禁对齐

## Goal

升级 Rust/TS 核心依赖至最新稳定版，去除 `lofty` 个人 fork patch 与外部 `libmpv2` 动态库依赖，统一 `lefthook`、`betterleaks`、`cargo-deny` 与 `mise.toml` 门禁，确保 Linux/Windows/macOS 默认构建零外部 C 动态库且 `pnpm qa` 全绿。

## Checklist

- [x] 移除 `libmpv2`、`mpv_backend`、`libmpv_backend` 与 `build.rs`，默认构建实现零外部系统动态库依赖（保留纯 Rust 后端过渡至 M1 Task 3）
- [x] 移除 `Cargo.toml` 中 `[patch.crates-io]` `lofty` fork，升级至官方 `lofty 0.26.0` 并通过 `lofty_reader` 与 `library_scan` 回归
- [x] 升级 Rust / TS 工具链依赖至最新兼容稳定版，修复编译与 Clippy 告警（`cargo clippy -- -D warnings`）
- [x] 替换 `.husky/` + `lint-staged` 为 `lefthook.yml`（pre-commit: `biome` / `rumdl` / `rustfmt` / `betterleaks`；pre-push: `docs:api:check`）并新增 `deny.toml`、`mise.toml`
- [x] 端到端运行 `pnpm qa`（含 `format:rs:check`、`lint:rs`、`test:rs`、`qa:ts`、`docs:api:check`）全部通过

## Verification & Spec Review

- **规范复核**：本次属于工具链、依赖升级与零外部动态库基座对齐，已遵循 `project-standards`（`lefthook` + `betterleaks` + `deny.toml` + `mise.toml` + `pnpm-workspace.yaml` 显式放行 `esbuild`），未引入新的通用架构模式，无需新增 `.trellis/spec/` 文档。
- **验证命令**：
  - `pnpm install --frozen-lockfile`（零告警）
  - `cargo clippy --all-targets --no-deps -- -D warnings`（0 告警）
  - `pnpm qa`（`qa:rs` + `qa:ts` + `docs:api:check` 全绿）
  - `git diff --no-color | betterleaks stdin --git-diff --redact --no-banner --no-color`（0 泄漏）
