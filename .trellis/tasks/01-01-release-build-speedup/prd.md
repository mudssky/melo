# Melo GitHub Release（Tauri 3 平台构建 28m）剖析与提速

## 1. 基线拆解（2027-01-01）

### 1.1 GitHub Release 近期实测总览

| Run ID | 版本 | 总耗时 | 关键形态与瓶颈 |
| --- | --- | --- | --- |
| `52669999944` | `v2.0.1` | 1111s (18.5m) | 历史对照：尚未引入 `lto="thin" + codegen-units=1`，三平台 Desktop 仅 10.1m / 14.2m / 17.7m |
| `53012836720` | `v2.4.1` | 3038s (50.6m) | 峰值原因：旧版 CLI/Desktop 拆分为两个 macOS job 抢占免费槽位，排队等待 34.6m（已由 `2aef3e4` 合并） |
| `53040039041` | `v2.5.0` | 1682s (28.0m) | 引入 `lto="thin" + codegen-units=1` 后典型基线；Windows 1615s / macOS 1378s / Linux 1203s |
| `53075400021` | `v2.5.1` | 1504s (25.1m) | 最新已发版本（`2aef3e4` 合并提交之前）；Windows 1441s / macOS 1323s / Linux 1234s |

### 1.2 Run `53040039041`（v2.5.0）三平台桌面构建步骤级拆解

| 阶段 / 子阶段 | `windows-amd64` (1615s) | `darwin-arm64` (1378s) | `linux-amd64` (1203s) | 说明 |
| --- | --- | --- | --- | --- |
| Runner 启动 + Checkout + Node/pnpm/Rust 工具链 | 45s | 22s | 23s | 含 `actions/checkout` / `pnpm` / `setup-node` / `rust-toolchain` |
| `Swatinem/rust-cache@v2` 恢复 | 1s (0% 命中) | 1s (0% 命中) | 0s (0% 命中) | Tag 作用域隔离导致 100% miss |
| Linux 系统库安装（`apt-get`） | — | — | 29s | 含 recommends 推荐包 |
| `pnpm install` + `pnpm web:build` | 8s | 7s | 4s | Web SPA 仅 ~0.4–0.7s |
| **Sidecar (`melo`) 三方依赖冷编译** | 262s (4.4m) | 195s (3.2m) | 163s (2.7m) | 400+ crates 冷编译 |
| **Sidecar (`melo`) 本体 + Thin LTO (`cgu=1`)** | **777s (12.9m)** | **745s (12.4m)** | **542s (9.0m)** | **最大单一瓶颈（占 sidecar 编译 75%–79%）** |
| Tauri `beforeBuildCommand`（Web 二次构建） | 2s | 3s | 2s | 收益极低（~2s），避免 Windows cmd JSON 转义风险暂不强行覆盖 |
| **Tauri (`src-tauri`) 依赖冷编译** | 199s (3.3m) | 176s (2.9m) | 162s (2.7m) | 独立 workspace 重复编译 `aws-lc-sys`/`reqwest`/`melo-audio-engine` 等 |
| **Tauri (`melo-desktop`) 本体 + Thin LTO (`cgu=1`)** | **242s (4.0m)** | **158s (2.6m)** | **169s (2.8m)** | 同样受 `lto="thin" + cgu=1` 单核串行拖累 |
| 安装包打包与签名（NSIS / DMG+codesign / AppImage+DEB） | 30s (+2s portable) | 15s (含 ad-hoc 签名与校验) | 85s (AppImage 83s + DEB 2s) | 完整保留，不做任何削弱 |
| 上传 Artifact | 3s | 5s | 6s | — |
| Post `Swatinem/rust-cache` 保存 + 收尾 | 39s (742 MB) | 46s (591 MB) | 12s (592 MB) | 写入一次性 `refs/tags/v*` 孤岛，后续永不被读取 |

### 1.3 根因定位

1. **单 CGU + 跨 crate Thin LTO 串行瓶颈（最大耗时源，占编译总时长 65%–79%）**：
   - `Cargo.toml` 与 `src-tauri/Cargo.toml` 的 `[profile.release]` 在 `44dde99` 中同时加入了 `lto = "thin"` 与 `codegen-units = 1`。
   - 结合 `v2.0.1`（无 LTO/cgu=1）与 `v2.5.0` 线上对照，桌面安装包体积几乎无差异（`.dmg` 27.02 vs 26.92 MiB、`.AppImage` 101.94 vs 102.39 MiB、`.deb` 30.18 vs 30.53 MiB），但三平台总耗时暴涨 **+41%～+127%**。
2. **`Swatinem/rust-cache` 路径配置 Bug**：
   - `release.yml` 与 `ci.yml`（`desktop-check`）中的 `workspaces` 误写为 `src-tauri -> src-tauri/target`，`Swatinem/rust-cache` 按相对路径拼出了不存在的 `src-tauri/src-tauri/target`，导致 `src-tauri/target` 从未被缓存。
3. **Tag 作用域缓存孤岛与配额挤占**：
   - 通过 `gh cache list` 实证，`v2.5.0` 与 `v2.5.1` 的 cache key 完全相同，但各自归属 `refs/heads/refs/tags/v2.5.x` 作用域且 `lastAccessedAt == createdAt`（0% 复用）。每次发版在 Post 步骤白白上传 ~3.5 GB 永不复用的缓存，并消耗 10 GB 仓库配额、加速驱逐 `master` 分支的有效 `ci.yml` 缓存。
4. **Workflow 规范缺口**：
   - `.github/workflows/{release,ci,auto-retry-release}.yml` 使用可移动 tag（`@v4`/`@v2`/`@stable`/`@v7`，且触发 GitHub Node.js 20 弃用告警），缺少 `timeout-minutes`、`persist-credentials: false`、顶层最小 `permissions` 下沉与显式 `CARGO_INCREMENTAL="0"`。

### 1.4 本地测试与 `[profile.release]` A/B 实测基线

- **L1/L2 本地测试基线（均处于 ≤ 60s 健康区，无需拆分或削弱）**：
  - `pnpm test:ts`：**11.65s**（根仓脚本 7 files / 34 tests 用时 0.43s；`@melo/web` 52 files / 186 tests 用时 10.05s）
  - `pnpm test:rs`（`cargo nextest`）：**32.99s**（冷）/ **18.51s–22.95s**（热），634 passed, 2 skipped
- **本地同机 4 核（`CARGO_BUILD_JOBS=4`, `CARGO_INCREMENTAL=0`）`melo` Release Profile A/B 实测**：

| 配置 | 仅 `melo` 本体耗时 | 全冷编总耗时 | 裸二进制 | `.tar.gz` 压缩包 | 相对基线 |
| --- | --- | --- | --- | --- | --- |
| 基线：`opt-level=3, lto="thin", cgu=1, strip="symbols"` | **576.22s** | ~740s（CI Linux 706s） | 60.93 MiB | 22.61 MiB（v2.5.1 线上） | — |
| 对比 A：`opt-level=3, lto="thin", cgu=16, strip="symbols"`（16 核） | 260.76s（16 核） | 277.96s（16 核） | 72.62 MiB | 26.95 MiB (+19.2%) | 4 核下 ThinLTO 仍重且产物更大 |
| **采用方案：`opt-level=2, lto=false, cgu=16, strip="symbols"`（4 核）** | **233.37s** | **405.90s**（含依赖 172.53s） | 71.23 MiB | **25.48 MiB** (+2.87 MiB，小于无 strip 的 v2.0.1 26.91 MiB) | **`melo` 本体 -59.5%（省 5.7m）** |

## 2. 已落地优化措施（Commit `35a4292`）

1. **优化双端 `[profile.release]`（`Cargo.toml`、`src-tauri/Cargo.toml`）**：
   - 改为 `opt-level = 2`、`strip = "symbols"`、`lto = false`、`codegen-units = 16`。
   - 保留符号剥离与标准 O2 优化（音频解码 `symphonia` SIMD 等完整生效）；`lto = false` 同时自动启用 `-C embed-bitcode=no`，同步压缩 `target/release` 与缓存体积。
2. **修复 Rust 缓存路径 Bug 并规范跨平台分键（`.github/workflows/release.yml`、`.github/workflows/ci.yml`）**：
   - 修正 `src-tauri -> src-tauri/target` 为 `src-tauri -> target`（`ci.yml` `desktop-check` 与 `release.yml` `build-release` 同步修复）。
   - `release.yml` 按目标平台配置 `shared-key: release-${{ matrix.target_label }}`，按 `matrix.build_desktop` 区分桌面（双 workspace）与 CLI-only（单 workspace）缓存路径，并设 `save-if: ${{ github.ref == 'refs/heads/master' }}`，避免 tag push 往一次性作用域白传 ~3.5 GB 孤岛缓存、同时支持在 `master` 上 `workflow_dispatch` 写入共享缓存供后续 tag 命中。
   - 显式声明 `CARGO_INCREMENTAL: "0"`、`HUSKY: "0"`、`CARGO_TERM_COLOR: always`；Linux `apt-get install` 增加 `--no-install-recommends`。
3. **对齐 `ci-playbook` GitHub Actions 公开仓规范（三份 workflow + 契约测试）**：
   - `release.yml` 顶层收紧为 `permissions: { contents: read }`，将 `contents: write` 下沉至 `publish-release` job；补齐 `concurrency` 与各 job `timeout-minutes`。
   - `ci.yml` 补充 `workflow_dispatch`、最小 `permissions`、仅在 PR 取消旧 run 的 `concurrency` 策略及 `timeout-minutes`。
   - `.github/workflows/{release,ci,auto-retry-release}.yml` 全部 26 处 `uses:` 固定为 40 位完整 commit SHA（升级至原生 Node 24 稳定版，消除 Node 20 弃用警告），全部 `actions/checkout` 配置 `persist-credentials: false`。
   - 在 `tests/dev-cli/release-scripts.test.ts` 新增契约测试，防止 SHA pinning、最小权限与 `src-tauri -> target` 路径回归。
   - **零削弱承诺**：版本对齐校验、Tauri/Apple 签名、`codesign --verify --deep --strict`、Windows 双轨打包、`latest.json`、`SHA256SUMS.txt`、Homebrew/Scoop 推送及 `cargo deny` 全部完整保留。

## 3. 预期收益（待下次正式 Release 线上实测核验）

叠加 `2aef3e4` 已落地的单平台 CLI+Desktop 复用，预期下次 Release（无 `master` release 缓存的纯冷编译）：

| 平台 Job | 基线 (`53040039041`) | 预期冷编译耗时 | 预期热缓存耗时（命中 `master` release 缓存） |
| --- | --- | --- | --- |
| `windows-amd64` | 1615s (26.9m) | **~900–960s (~15–16m，-40%～-44%)** | ~450–520s (~7.5–8.5m) |
| `darwin-arm64` | 1378s (23.0m) | **~560–620s (~9.5–10.5m，-55%～-59%)** | ~250–320s (~4.5–5.5m) |
| `linux-amd64` | 1203s (20.1m) | **~750–820s (~12.5–13.5m，-32%～-38%)** | ~420–480s (~7–8m) |
| 整条 Release（端到端） | 1682s (28.0m) | **~16–17m（-40% 左右）** | ~8–9m |

> 注：以上线上耗时为基于 `v2.0.1` 历史实测与本地 4 核 A/B 实测的推算值，待推送后下次正式发版实跑确认并回填实测数据。

## 4. 本地验收结果

- `cargo metadata --no-deps`（根 `Cargo.toml` 与 `src-tauri/Cargo.toml`）：通过
- `pnpm version:check`：通过（5 处 manifest 统一为 `v2.5.1`）
- `pnpm qa`（Biome format/lint 零警告 + `tsc` + Vitest 7+52 文件 / 35+186 tests + `cargo fmt` + `cargo clippy -D warnings` + `cargo nextest` 634 tests + OpenAPI 漂移检查）：全绿
- `yq` YAML 语法 + 40 位 SHA pinning + `timeout-minutes` + `persist-credentials: false` 校验（覆盖全部 3 个 workflow / 7 个 job / 26 处 `uses:`）：全绿
- `betterleaks` diff 与 pre-commit 扫描：0 泄露

## 5. 剩余建议（后续可选演进）

1. **按需预热 `master` Release 缓存**：依赖大幅升级后，可通过 `master` 上的 `workflow_dispatch` 发版（或后续按需增设仅手动触发的 cache warmup workflow）将三平台 `release-<target>` 依赖写入 `refs/heads/master`，使后续所有 `v*` tag push 直接跳过 ~3–7m 依赖冷编译。
2. **中长期架构减负（非本次范围）**：
   - 将根 crate `melo`（290 个 `.rs` 文件单 crate）逐步拆出高频纯领域/协议子 crate，可进一步缩短主 crate 增量与全量编译时间；
   - `src-tauri` 与根 workspace 存在 231 个完全同版本重复依赖，后续若版本收敛为单一 workspace，可彻底消除 `aws-lc-sys`/`reqwest`/`melo-audio-engine` 二次编译。
3. **CI 现状附注**：近期 GitHub `ci.yml` 在 Rust 1.101.0 上因 `src/domain/library/fingerprint/matcher.rs:264` 触发新 `clippy::needless_bool` 报错（与本次 Release 提速任务无关，建议另起小修提交）。

## Acceptance Criteria

- [x] 完整记录 GitHub Release 三平台步骤级基线与本地测试基线。
- [x] 实施安全无妥协的缓存/构建提速优化（零削弱签名、校验与发布契约）。
- [x] 完整本地门禁、YAML/SHA 校验与公开仓安全扫描全绿。
