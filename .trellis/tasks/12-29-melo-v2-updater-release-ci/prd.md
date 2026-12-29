# 自动更新机制（Tauri Updater + CLI 自更新）与发版 CI/CD 流水线

## Goal

在 Melo v2 MVP 正式发版之前，完成桌面端与 CLI 双端自动更新闭环，并搭建标准化的持续集成与多平台发版流水线，实现打 Tag 自动产出签名安装包、CLI 二进制与更新清单。

## Key Decisions

- **桌面端自动更新（Tauri v2 Updater）**：接入 `tauri-plugin-updater`，启动时静默检查 `latest.json`（含签名校验），前端设置页提供「检查更新 / 一键下载安装重启」入口。
- **CLI 自更新（`melo update`）**：提供 `melo update [--check] [--version <tag>]`，拉取 Release 资产、执行 SHA-256 校验并原子替换当前可执行文件（跨平台支持 Linux / macOS / Windows）。
- **质量门禁与发版 CI/CD**：
  - PR / Push CI：并行运行 `pnpm qa`（Biome + TS typecheck + Vitest + Rust fmt/clippy/nextest + OpenAPI 零漂移校验）与 `cargo deny check`；
  - Tag 发版 CI（`v*`）：矩阵构建 Linux / macOS / Windows 桌面端（Tauri v2 bundle + updater 签名）与 CLI 产物，自动生成 `SHA256SUMS` 与 `latest.json` 并发布到 Release。

## Checklist

- [ ] 接入 `tauri-plugin-updater` 并在前端设置页提供检查更新与安装重启交互
- [ ] 实现 CLI `melo update`（版本检查、SHA-256 校验、原子替换）及单元测试
- [ ] 编写 PR 质量门禁工作流（`pnpm qa` + `cargo deny check` + `pnpm web:build`）
- [ ] 编写 Tag 多平台发版工作流（Tauri 桌面安装包签名 + `latest.json` + CLI 制品归档）
- [ ] `pnpm qa` 与 `pnpm desktop:check` 全部通过
