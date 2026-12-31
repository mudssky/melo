# 修复 macOS 桌面端打包裸签名损坏与 xattr 去隔离报错

## Background

在 macOS（实测 macOS 27.3.1 / Apple Silicon arm64 + Homebrew 7.0.25）首次通过 Homebrew Cask（`brew install --cask mudssky/tap/melo`）安装 `Melo v2.4.1` 桌面端时，用户遇到两层叠加阻碍导致应用无法启动：

1. **未配置 Apple 商业证书时，Tauri 打包出的 `Melo.app` 签名格式不完整**：
   - `codesign -dvv /Applications/Melo.app` 显示只有 Rust linker 级裸签名：`flags=0x20002(adhoc,linker-signed)`、`Info.plist=not bound`、`Sealed Resources=none`；
   - `codesign --verify --deep --strict` 与 `spctl --assess` 直接报错：
     `code has no resources but signature indicates they must be present`；
   - 在本机补执行 `codesign --force --deep --sign - /Applications/Melo.app` 后，主程序与内嵌 sidecar `Contents/MacOS/melo` 均通过校验（`valid on disk`、`satisfies its Designated Requirement`）并可正常启动。
2. **去隔离命令 `xattr -cr` 在新版 macOS 上会撞受内核保护的 `com.apple.provenance` 报错**：
   - 现代 macOS 会对下载的应用写入 `com.apple.provenance`（受内核保护）与 `com.apple.quarantine`；
   - 项目当前在 `.github/workflows/release.yml`、`scripts/generate-pkg-manifests.mjs`（Homebrew Cask caveats）和 `src-tauri/README.md` 均推荐 `xattr -cr /Applications/Melo.app`；
   - `-c` 企图清空全部扩展属性，触碰 `com.apple.provenance` 直接失败并报 `xattr: [Errno 1] Operation not permitted`；
   - 实测改用 `xattr -rd com.apple.quarantine /Applications/Melo.app` 仅移除隔离属性即可一次成功（注意：最新版 Homebrew 7.x 已移除 `--no-quarantine` 参数，不得推荐该过时参数）。

## Goal

1. **为未配置 Apple 商业证书的 macOS Tauri 构建补齐合规深度 ad-hoc 签名**：
   - 在 `scripts/run-tauri-build.mjs`（及相关构建流程）中，当运行在 macOS（`darwin`）且 `APPLE_CERTIFICATE` 与 `APPLE_SIGNING_IDENTITY` 均未配置时，自动启用 ad-hoc 签名（如注入 `APPLE_SIGNING_IDENTITY="-"` 或在 `.app` 组装后、生成 `.dmg` / updater `.tar.gz` 前执行 `codesign --force --deep --sign -`），确保 `Info.plist`、资源密封与内嵌 `Contents/MacOS/melo` sidecar 均具备完整有效签名；
   - 若已配置正式 `APPLE_CERTIFICATE` / `APPLE_SIGNING_IDENTITY`，保持原有商业签名与公证流程不变。
2. **在 Release CI 中增加 macOS 产物签名门禁校验**：
   - 在 `.github/workflows/release.yml` 的 `build-desktop`（`runner.os == 'macOS'`）阶段，对生成的 `Melo.app` 执行 `codesign --verify --deep --strict --verbose=2`，防止再次发布签名不完整的桌面端包。
3. **统一修正所有 macOS 去隔离指引与 Homebrew Cask 模板**：
   - 将以下位置的 `xattr -cr /Applications/Melo.app` 全部替换为 `xattr -rd com.apple.quarantine /Applications/Melo.app`：
     - `scripts/generate-pkg-manifests.mjs`（Homebrew Cask `caveats`）
     - `.github/workflows/release.yml`（GitHub Release 说明）
     - `src-tauri/README.md`
   - 明确不引入已被现代 Homebrew 移除的 `--no-quarantine` 提示。
4. **补充脚本单元测试**：
   - 为 `scripts/run-tauri-build.mjs` 补充单测覆盖 macOS 无证书自动补 ad-hoc 签名、有商业证书透传不变、非 macOS 平台不注入 `APPLE_SIGNING_IDENTITY` 等场景；
   - 同步更新 `scripts/generate-pkg-manifests.mjs` 相关测试断言。

## Acceptance Criteria

- [x] `scripts/run-tauri-build.mjs` 在 macOS 无商业签名配置时能确保产出的 `Melo.app`（含 `Contents/MacOS/melo` sidecar）完成合规 ad-hoc 签名；有正式签名配置与非 macOS 平台行为不受影响。
- [x] `.github/workflows/release.yml` 在 macOS 桌面端构建阶段增加 `codesign --verify --deep --strict --verbose=2` 校验门禁，确保进入 `.dmg` 与 updater `.tar.gz` 的 `.app` 通过 `valid on disk` 验证。
- [x] `scripts/generate-pkg-manifests.mjs`、`.github/workflows/release.yml`、`README.md` 与 `src-tauri/README.md` 中的 macOS 去隔离命令统一更新为 `xattr -rd com.apple.quarantine /Applications/Melo.app`，且无推荐 `xattr -cr` 或失效 `--no-quarantine` 残留。
- [x] 对应 Node 脚本单元测试与仓库校验全部通过。
