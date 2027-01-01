# Melo Desktop (Tauri v2)

顶层 `src-tauri/` 使用 **Tauri v2 + Rust 2024 + `tauri-specta`** 打包与 Web 端共享的 `apps/web` 前端，并在应用生命周期内按需托管本地 `melo` daemon sidecar。

## 架构与核心能力

```text
Tauri v2 Desktop App
├── Main Window / Mini Capsule    → 单 WebView 原地变形（主窗 ↔ 340×68 胶囊 / 340×360 队列，18px 边缘磁吸）
├── Desktop Lyrics Window         → 按需创建的透明穿透桌面歌词窗（/?window=desktop-lyrics）
├── Native Integrations           → 系统托盘 · 全局媒体快捷键 · souvlaki (SMTC/MPRIS/NowPlaying) · 原生选目录/拖放
├── Remote & Offline Cache        → 多远端 Profile 切换 · 三件套明文缓存池 (audio/artwork/lyrics) · 离线播放事件补报
├── Updater                       → tauri-plugin-updater（Ed25519 验签静默检查 + 一键安装重启）
└── Sidecar                       → binaries/melo-<host-triple>（本地模式下托管 melo daemon run @ 127.0.0.1:38123）
```

- **Sidecar 复用**：本地模式启动时若 `127.0.0.1:38123` 已有 daemon 运行，则直接复用（不二次 spawn，退出不终止外部进程）；由本壳启动的 sidecar 退出时通过纯 Rust TCP POST `/api/system/shutdown` 优雅关闭。
- **类型安全 IPC**：所有 Tauri Command 与 Event 通过 `tauri-specta` 导出强类型绑定到 `apps/web/src/desktop/bindings.ts`（由 `cargo test --manifest-path src-tauri/Cargo.toml` 中的导出测试校验同步）。

## 环境前置

| 依赖 | 说明 |
| --- | --- |
| Rust stable (`1.87+`) | Rust 2024 Edition，可执行 `cargo build --bin melo` |
| Node `22+` + `pnpm 10+` | 仓库根 workspace |
| Tauri CLI | 根 devDependency `@tauri-apps/cli`（`pnpm exec tauri`） |
| macOS | Xcode Command Line Tools |
| Linux | `libasound2-dev libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev pkg-config` |

> Linux 若安装了 Homebrew 导致 `pkg-config` 被遮蔽，可执行 `PKG_CONFIG=/usr/bin/pkg-config pnpm desktop:check`。

## 开发与打包

```bash
# 在仓库根安装依赖
pnpm install

# 准备 debug sidecar 并启动桌面开发（Vite 默认运行在 http://localhost:5173）
pnpm desktop:dev

# 校验 sidecar 存在性、src-tauri 编译、Clippy 与单元测试
pnpm desktop:check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml

# 构建 release sidecar、Web SPA 与平台安装包
pnpm desktop:build

# 从 Linux/其他开发机将当前工作区增量同步到内网 macOS 构建并推送安装（无需等 CI 发版）
pnpm desktop:push-mac -- --build-host my-macbook
pnpm desktop:push-mac -- --build-host my-mac-builder --target-host my-macbook
# 仅改了 apps/web 或 src-tauri 时跳过重编 sidecar（30 秒级）
pnpm desktop:push-mac -- --build-host my-mac-builder --target-host my-macbook --skip-sidecar
```

> 也可用环境变量 `MELO_MAC_BUILD_HOST` / `MELO_MAC_TARGET_HOST` / `MELO_MAC_BUILD_DIR` 替代命令行参数；支持 `--dry-run` 预览完整计划。

安装包输出目录位于 `src-tauri/target/**/release/bundle/`（macOS `.dmg`/`.app.tar.gz`、Windows NSIS `.exe`、Linux `.AppImage`/`.deb`）。

## 自动更新与分发说明

- **Tauri Updater 验签**：Ed25519 公钥配置在 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`，GitHub Actions 发版时使用 `TAURI_SIGNING_PRIVATE_KEY` 对安装包签名并生成 `latest.json`。
- **macOS Gatekeeper**：未配置 Apple 商业公证证书时，构建脚本会自动启用深度 ad-hoc 签名；首次打开若被 Gatekeeper 拦截，可执行 `xattr -rd com.apple.quarantine /Applications/Melo.app`（仅移除隔离属性，避免 `xattr -cr` 触碰受系统保护的 `com.apple.provenance`）。
- **Windows SmartScreen**：未配置 EV 商业代码签名证书时，首次运行安装包可能需要点击“更多信息 → 仍要运行”。

## Sidecar 二进制命名

`externalBin: ["binaries/melo"]` 按 host triple 查找：

| 平台 | 文件 |
| --- | --- |
| macOS Apple Silicon | `binaries/melo-aarch64-apple-darwin` |
| macOS Intel | `binaries/melo-x86_64-apple-darwin` |
| Windows | `binaries/melo-x86_64-pc-windows-msvc.exe` |
| Linux | `binaries/melo-x86_64-unknown-linux-gnu` |

```bash
pnpm desktop:prepare                              # 构建 debug melo 并拷贝
pnpm desktop:prepare:release                      # 构建 release melo 并拷贝
node scripts/prepare-desktop-sidecar.cjs --ensure # 已有 triple 文件则跳过
```
