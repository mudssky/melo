# 自动更新机制（Tauri Updater + CLI 自更新）与发版 CI/CD 流水线（方案已确认）

## Goal

在 Melo v2 正式发版之前，完成桌面端与 CLI 双端自动更新闭环，搭建基于 GitHub Actions + GitHub Releases 的多平台发版 CI/CD 流水线，并打通既有 `mudssky/homebrew-tap`（Formula + Cask）、`mudssky/scoop-bucket` 与幂等一键安装脚本的多渠道分发。

---

## 已确认设计决策（2026-12-29 定稿）

### 1. 构建与发版真源：GitHub Actions + GitHub Releases

- **PR / Push 质量门禁工作流**：并行运行 `pnpm qa`（Biome format/lint + TS typecheck + Vitest + `cargo fmt` + `cargo clippy -D warnings` + `cargo nextest` + OpenAPI 零漂移校验）、`cargo deny check` 与 `pnpm web:build`。
- **Tag 发版工作流（`v*`）**：以 GitHub Releases 作为唯一真源，自动产出各平台桌面安装包、CLI 压缩包、`latest.json`（含 Ed25519 签名）与 `SHA256SUMS.txt`；Updater 与 CLI 自更新均预留可选镜像/代理前缀，兼顾国内网络体验。

### 2. 目标平台矩阵与产物清单

- **Tauri v2 桌面端安装包**：
  - `darwin_arm64`（Apple Silicon）：`.dmg` + updater `.app.tar.gz`（不编 Intel Mac）；
  - `windows_amd64`：NSIS `.exe`（Tauri v2 官方主推，支持无 UAC 静默自更新）；
  - `linux_amd64`：`AppImage` + `.deb`。
- **独立 CLI 压缩包**（单包同时包含 `melo` 主程序 [内嵌 WebUI/daemon/TUI] 与 `melo-mcp` stdio MCP 桥接程序）：
  - `darwin_arm64`（`.tar.gz`）
  - `linux_amd64`（`.tar.gz`）
  - `linux_arm64`（`.tar.gz`，GitHub `ubuntu-24.04-arm` 原生编译，适配树莓派 / ARM VPS / ARM NAS）
  - `windows_amd64`（`.zip`）

### 3. 签名与公证策略

- **Tauri Updater 签名（必做、零成本）**：使用 `tauri signer generate` 生成 Ed25519 密钥对，私钥存 GitHub Secrets，公钥写入 `src-tauri/tauri.conf.json`，确保更新包防篡改。
- **OS 系统级签名（无证书优雅降级）**：CI 为 Apple Developer / Windows 代码签名证书预留可选 Secret 开关（配置即自动签名与公证，未配置时不阻断发版），Release Notes 自动附带 macOS 首次打开 `xattr -cr` 指引。

### 4. 统一版本号管理与强校验

- 桌面端（`src-tauri/tauri.conf.json` / `src-tauri/Cargo.toml`）、Rust Core & CLI（`Cargo.toml`）、根仓及 Web 前端（`package.json` / `apps/web/package.json`）**统一同号发布**（如 `2.0.0` 对应 tag `v2.0.0`）。
- 提供轻量版本同步脚本一键 bump 所有版本文件；Tag 发版 CI 第一步强校验「Tag 版本 == 仓内所有 manifest 版本」，不一致立即失败拦截。

### 5. 双端自动更新体验

- **桌面端（`tauri-plugin-updater`）**：
  - 应用启动后静默检查一次 `latest.json`（不弹窗打断听歌）；
  - 发现新版本时在侧边栏底部 / 设置页显示温和红点提示，点击查看更新日志并一键下载、验签、安装重启。
- **CLI / 服务端（`melo update`）**：
  - 支持 `melo update [--check] [--version <tag>] [--mirror <prefix>]`；
  - 下载目标平台压缩包并强制校验 `SHA256SUMS.txt` 后原子替换 `melo`（及同目录 `melo-mcp`），Windows 兼容运行中 `.exe` 改名替换；
  - 更新完成后仅给出清晰重启提示（如 `systemctl --user restart melo`），不擅自强制杀停外部托管服务。

### 6. 多渠道包管理与一键安装脚本

直接复用现有个人分发仓库，遵循 `askify` 既有自动化脚本范式：

- **`mudssky/homebrew-tap`（Formula + Cask）**：
  - Formula `melo.rb`（macOS arm64 + Linux amd64/arm64）：`brew install mudssky/tap/melo`，安装 `melo` 与 `melo-mcp`；
  - Cask `Casks/melo.rb`（macOS arm64 桌面端 `.dmg`）：`brew install --cask mudssky/tap/melo`；
  - 发版 CI 尾部由 manifest 生成脚本根据本次 `SHA256SUMS.txt` 自动更新并推送至 `mudssky/homebrew-tap`。
- **`mudssky/scoop-bucket`**：
  - 新增 `melo.json`（与 `askify.json` 同构）：`scoop install mudssky/melo`，安装 `melo.exe` 与 `melo-mcp.exe`，并随发版 CI 自动更新推送。
- **幂等一键安装脚本**（`scripts/install.sh` + `scripts/install.ps1`）：
  - 面向无 Homebrew / Scoop 的 Linux 服务器、VPS 与新环境；
  - 自动探测 OS/架构、支持 `--version` / `--mirror` / 自定义安装目录、校验 `SHA256SUMS.txt`、**重跑幂等**（同版本已装则跳过），一次装齐 `melo` 与 `melo-mcp`。

---

## Checklist（获批开工后实施，前置依赖 `12-29-melo-v2-tauri-desktop`）

- [x] 确认发版渠道、平台矩阵、签名降级策略、版本统一校验及 Homebrew/Scoop/一键安装脚本方案
- [x] 统一仓内版本号（`2.0.0`）并提供 `scripts/version-sync.mjs` bump/校验脚本与 `pnpm version:check`
- [x] 接入 `tauri-plugin-updater` 与端点配置，并在前端侧边栏/设置页实现启动静默检查与一键更新重启交互
- [x] 实现 CLI `melo update`（版本检查、镜像前缀、`SHA256SUMS.txt` 校验、跨平台原子替换）及单元测试
- [x] 编写 PR 质量门禁工作流（`.github/workflows/ci.yml`）与 Tag 多平台发版工作流（`.github/workflows/release.yml`）
- [x] 编写 `scripts/generate-pkg-manifests.mjs` 自动更新 `mudssky/homebrew-tap`（`melo.rb` + `Casks/melo.rb`）与 `mudssky/scoop-bucket`（`melo.json`）及单元测试
- [x] 编写跨平台幂等一键安装脚本（`scripts/install.sh` 与 `scripts/install.ps1`）
- [x] `pnpm qa` 与 `pnpm desktop:check` 全部通过
