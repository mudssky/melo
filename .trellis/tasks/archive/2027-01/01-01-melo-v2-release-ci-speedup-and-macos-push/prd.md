# 优化 Release CI 单平台复用 Sidecar 构建并新增 macOS 桌面端内网快速构建推送脚本

## Background

在高频迭代 Melo 桌面端（特别是 macOS Apple Silicon）时，当前发布与本地验收链路存在两个效率瓶颈：

1. **Release CI 重复编译与双倍 Runner 排队**：
   - `.github/workflows/release.yml` 将 `build-cli`（4 平台）与 `build-desktop`（3 平台）拆为 7 个独立 job，导致 `darwin-arm64`、`windows-amd64`、`linux-amd64` 各编译**两遍**完整的 Web SPA 与 Rust `melo` 二进制，且 macOS 需要排队申请两次 `macos-15` runner。
2. **开发机（Linux）与 macOS 桌面端迭代缺少快速内网推送通道**：
   - Linux 开发机无法直接交叉编译 macOS `.app`，每次改完 `src-tauri/` 原生代码只能等正式发版 CI 跑完十几分钟再升级。
   - 若直接利用内网已有 macOS 设备（独立构建机或目标 MacBook 本机）做增量编译（保留 Rust `target/` 与 `node_modules/` 缓存），可将端到端更新缩短到 1–2 分钟（跳过 sidecar 时甚至 30 秒级）。

## Goal

### 方案 2：Release CI 单平台复用构建优化

- 合并 `.github/workflows/release.yml` 中 `build-cli` 与 `build-desktop` 为统一的 `build-release` 矩阵（4 个平台 runner，覆盖全部 4 份 CLI 制品与 3 份 Desktop 制品）：
  - 每个平台仅执行一次 `pnpm install` + `pnpm web:build` + `cargo build --release --bin melo`；
  - 立即打包并上传 `cli-${{ matrix.target_label }}`；
  - 当 `matrix.build_desktop == true` 时，直接通过 `node scripts/prepare-desktop-sidecar.cjs --release --skip-build` 复用刚编好的 `target/release/melo` 拷贝至 `src-tauri/binaries/`，再执行 `node scripts/run-tauri-build.mjs`、macOS `codesign --verify --deep --strict` 门禁与 Windows portable 打包，最后上传 `desktop-${{ matrix.target_label }}`；
  - 产物名称、目录结构与下游 `publish-release`（`latest.json`、`SHA256SUMS.txt`、Homebrew Tap、Scoop Bucket）100% 兼容。
- 扩展 `scripts/prepare-desktop-sidecar.cjs` 支持 `--profile <name>`（如 `release-fast`），兼容既有 `--release`、`--skip-build`、`--ensure`。

### 方案 1：通用参数化 macOS 内网快速构建推送脚本

- 新增 `scripts/push-macos-desktop.mjs`（配类型声明 `scripts/push-macos-desktop.d.mts` 与 `package.json` 入口 `pnpm desktop:push-mac`）：
  - **纯参数/环境变量驱动，严禁硬编码任何个人主机名、IP 或私有路径**：
    - `--build-host <ssh-host>` / `MELO_MAC_BUILD_HOST`（必填）：执行增量编译的 macOS 主机；
    - `--target-host <ssh-host>` / `MELO_MAC_TARGET_HOST`（可选，默认等于 `--build-host`）：安装 `/Applications/Melo.app` 的目标 Mac（支持“单 Mac 自编自装”或“常驻 Mac 构建机 → 通过控制机 SSH 管道中转推送到目标 MacBook”双模式，无需两台 Mac 互信）；
    - `--remote-dir <path>` / `MELO_MAC_BUILD_DIR`（默认 `~/Library/Caches/melo-dev-build`）：持久化构建缓存目录，保留 `target/`、`src-tauri/target/`、`node_modules/` 与 `src-tauri/binaries/`；
    - `--profile <release-fast|release>`（默认 `release-fast`）：sidecar 构建 profile；
    - `--skip-sidecar`：仅改 `apps/web` 或 `src-tauri/` 时跳过重编 `melo` sidecar，秒级增量打包；
    - `--app-dir <path>`（默认 `/Applications`）、`--no-restart`、`--dry-run`。
  - **完整安全安装链路**：
    - `rsync` 同步当前工作区源码（支持未提交的 WIP 改动，排除 `target` / `node_modules` / `.git` / `.trellis` / `src-tauri/binaries`）；
    - 在 macOS 构建机增量构建 Web SPA、可选 sidecar 与 `run-tauri-build.mjs --bundles app`（自动深度 ad-hoc 签名并跳过 `.dmg` 提速），并强制执行 `codesign --verify --deep --strict`；
    - 在目标 Mac 上优雅停止旧进程（可选）、原子替换 `/Applications/Melo.app`、`xattr -rd com.apple.quarantine` 精准去隔离（不触碰 `com.apple.provenance`）、复验签名并重新拉起 `Melo.app`。
- 在 `src-tauri/README.md` 补充使用说明（仅用占位主机名）。

## Scope

- `.github/workflows/release.yml`
- `scripts/prepare-desktop-sidecar.cjs`
- `scripts/push-macos-desktop.mjs` & `scripts/push-macos-desktop.d.mts`
- `package.json`
- `src-tauri/README.md`
- `tests/dev-cli/release-scripts.test.ts`

## Acceptance Criteria

- [x] `.github/workflows/release.yml` 合并为单平台 `build-release` 矩阵（4 runner），复用 `target/release/melo`（`--skip-build`），保留全套 CLI/Desktop 产物命名、Windows portable 打包与 macOS `codesign --verify --deep --strict` 门禁。
- [x] `scripts/prepare-desktop-sidecar.cjs` 支持 `--profile <name>` 且完全向后兼容原有参数。
- [x] `scripts/push-macos-desktop.mjs` 支持单机与双机 SSH 管道推送、`--skip-sidecar`、`--profile`、`--no-restart`、`--dry-run`、环境变量覆盖，且仓库内无任何个人主机名/IP 泄露。
- [x] `tests/dev-cli/release-scripts.test.ts` 新增单测覆盖 `push-macos-desktop.mjs` 规划/参数解析/双机管道命令与 `release.yml` 单次编译复用结构；`pnpm test:dev-cli`、`pnpm typecheck`、`biome check`、`rumdl` 全部通过。
