# 修复桌面端远端模式默认走远端 Daemon 发声导致本机无声问题

## Background

在 Tauri 桌面端（如 macOS MacBook Air）切换至远端自托管服务端模式后，用户点击播放时进度条正常推进，但本机完全没有声音：

- 实测远端服务端 `/api/player/status` 处于 `playback_state: "playing"`，说明桌面端把播控指令发给了远端无头服务器的 Rust 音频引擎；
- 根因在于 `apps/web/src/features/player/playerStore.ts` 的 `resolveInitialOutputTarget()` 写死了 `isTauriDesktop() ? 'daemon' : 'browser'`，未区分当前连接的是本机独立 sidecar 还是远端非 loopback 服务端；
- 同时在 `DesktopRemotePanel.tsx` 与 `DesktopRuntimeBridge.tsx` 中切换或恢复至远端模式时，未同步将 `outputTarget` 切换为本机发声（`'browser'`），且 UI 文案仍把 `'daemon'` 标作“桌面默认”，容易误导用户。

## Goal

1. **按连接目标智能决定默认出声通道**：
   - `playerStore.ts` 新增 `isLoopbackApiBaseUrl(url)` 与 `syncOutputTargetForConnectionMode(mode, options?)`：
     - `resolveInitialOutputTarget()` 在 Tauri 桌面端仅当 `baseUrl` 为空或指向 loopback（`127.0.0.1` / `localhost` / `[::1]`）时默认 `'daemon'`；指向远端非 loopback 地址时默认 `'browser'`（本机拉流/离线缓存发声）。
     - 启动恢复（`DesktopRuntimeBridge`）遇到 `connection_mode === 'remote'` 且用户未显式锁定通道时，自动对齐为 `'browser'`；若用户主动在远端模式下切过 `'daemon'` 遥控远端音箱，则尊重其显式选择。
     - 显式切换模式（`DesktopRemotePanel` 切换至远端 / 保存并连接远端）时，自动切为 `'browser'` 本机发声；切回「本机独立模式」时自动恢复为 `'daemon'` 本机纯 Rust 引擎。
2. **输出通道文案随模式清晰区分**：
   - 在 `AudioStatusPopover.tsx` 与 `AudioSettingsView.tsx` 中，桌面端处于远端模式时明确标出「本机发声（远端默认）」与「遥控远端服务端（无头服务器无声）」，消除混淆。
3. **补充单测覆盖**：
   - 在 `playerStore.test.ts` 中覆盖 loopback 判断、远端模式自动切本机发声、切回本机恢复 Rust 引擎以及显式覆盖保留逻辑。

## Acceptance Criteria

- [x] `playerStore.ts` 新增 `isLoopbackApiBaseUrl` 与 `syncOutputTargetForConnectionMode`，远端模式默认本机发声（`'browser'`），本机独立模式默认纯 Rust 引擎（`'daemon'`）。
- [x] `DesktopRuntimeBridge.tsx` 与 `DesktopRemotePanel.tsx` 接入模式联动切换，切入远端模式时自动在当前电脑出声并同步档案音质到 `streamQuality`，去除设备歧视文案（改为按场景描述）。
- [x] `AudioStatusPopover.tsx` 与 `AudioSettingsView.tsx` 针对桌面端远端模式展示清晰准确的出声通道文案。
- [x] `apps/web` 单测、TypeScript 类型检查与 Biome 全部通过，并推送至 MacBook Air 真机验证播放发声正常。
