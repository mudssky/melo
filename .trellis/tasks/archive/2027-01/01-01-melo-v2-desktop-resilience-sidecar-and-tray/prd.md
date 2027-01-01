# 桌面端启动防卡死、远端模式 Sidecar 按需启停与系统托盘实用控制方案

> 状态：`in_progress`（四项决策已确认并实现，正在真机验收）

## Background & 实机取证

在 macOS（Apple Silicon）上启动 `Melo.app v2.5.1`（已配置连接远端自托管服务端 `http://...`）时，观察到界面卡在「正在连接 Melo 服务…」，同时暴露出桌面端架构上的四项共性问题：

1. **启动卡死在「正在连接 Melo 服务…」**：
   - `apps/web/src/App.tsx` 中 `<AuthGate>` 包裹了 `<DesktopRuntimeBridge />`——`DesktopRuntimeBridge` 负责从 `desktop.json` 恢复连接模式/地址/Token，但被困在 `AuthGate` 内部，导致 `AuthGate` 首屏请求 `/api/auth/status` 时无法先同步桌面配置。
   - `apps/web/src/features/auth/AuthGate.tsx` 的 `useQuery` 没有请求超时（无 `AbortController` 超时），且默认 `networkMode: 'online'`，一旦请求挂起或环境误判离线，页面会无限停留在 `正在连接 Melo 服务…`，既无错误反馈，也无「重试 / 切回本机 / 打开设置」逃生按钮。
   - 打包出的 `Melo.app/Contents/Info.plist` **缺少 `NSAppTransportSecurity` 配置**（未启用 `NSAllowsArbitraryLoads` / `NSAllowsLocalNetworking`），macOS `WKWebView` 对非 `localhost` / 非 `.local` 的内网或 Tailscale 明文 `http://` 地址（如 `.internal` / `100.x.x.x`）会受到 ATS 限制。
2. **远端模式下仍在无条件空跑本机 Sidecar**：
   - `src-tauri/src/lib.rs` 在 `.setup()` 阶段同步无条件执行 `start_daemon_sidecar()`（实测远端模式下本机仍常驻 `melo daemon run` 占着端口 `38123` 与内存），且 `desktop_set_connection_mode` 切换模式时完全不管理 sidecar 生命周期。
   - 远端模式下播放与离线缓存池全部由 WebView + Rust `OfflineCacheManager` 独立完成，**完全不需要本机 `melo daemon run`**。
3. **WebView 断连 / 卡死缺少防白屏体系**：
   - 当前 UI 壳被网络门禁阻塞，且没有原生层恢复入口，一旦 WebView 卡死或异常白屏，用户只能手动强杀进程。
4. **系统托盘右键菜单功能过少**：
   - `src-tauri/src/tray.rs` 目前仅含窗口显隐、迷你模式、歌词锁定、播控与退出，缺少「刷新界面（重载 WebView）」「重启应用」「切回本机模式 / 打开远端设置」「打开配置与日志目录」等高频排障与切换操作。

## 方案讨论与设计草案

### 议题 1：根治启动卡死 & WebView 白屏（「三层防线」）

1. **第一层 · Local-First 永不阻塞首屏 + 启动配置前置注入**：
   - 将桌面端启动配置恢复（`desktop.json` → `baseUrl` / `token` / `connectionMode`）移到 `<AuthGate>` 之前（或由 Tauri 在创建主窗口前通过 `initialization_script` 同步注入 `window.__MELO_DESKTOP_BOOTSTRAP__`，彻底消除异步竞态）。
   - 为 `AuthGate` 的 `/api/auth/status` 请求加 **硬超时（如 3–4 秒 `AbortController`）** 与 `networkMode: 'always'`；超时或失败后 **绝不无限转圈**，直接放行进入主界面（由离线横幅 + 诊断卡片接管）或在 1.5s 后提供内联操作按钮（「重试」「跳过进入设置」「切回本机独立模式」）。
   - **macOS ATS 配置**：新增 `src-tauri/Info.plist`（在 `tauri.conf.json` 的 `bundle.macOS` 或约定位置自动合并）声明 `NSAppTransportSecurity`（`NSAllowsArbitraryLoads: true` 或 `NSAllowsArbitraryLoadsInWebContent: true` + `NSAllowsLocalNetworking: true`），确保自托管局域网 / Tailscale / `.internal` HTTP 服务端在 `WKWebView` 中稳定可连。
2. **第二层 · 前端错误边界与断连兜底页**：
   - 强化 `AppErrorBoundary`，在桌面端崩溃页直接提供「刷新界面」「切回本机独立模式」「重启应用」原生 IPC 按钮。
3. **第三层 · 原生层逃生舱（托盘 & 菜单栏）**：
   - 即使 WebView 渲染进程白屏或 JS 死循环，原生 Rust 托盘仍可一键重载 WebView 或重启整个应用。

### 议题 2：远端模式下本机 Sidecar 按需启停

- **启动时按模式决策**：
  - `ConnectionMode::Local`：启动（或复用外部）本机 sidecar，且改为后台异步拉起，不阻塞主窗口显示。
  - `ConnectionMode::Remote`：**跳过启动本机 sidecar**，实现远端模式零冗余进程、更快冷启动。
- **运行中切换模式联动生命周期**：
  - `Local → Remote`：若 `owns_sidecar == true`（由本壳自行拉起，非用户外部启动），优雅调用 `stop_daemon_sidecar()` 关闭释放内存与端口；若是复用的外部 daemon（`owns_sidecar == false`）则保持不动。
  - `Remote → Local`：即时按需 `start_daemon_sidecar()` 并返回就绪后的 `base_url` 给前端。
- **边界情况**：用户从远端离线页点击「切回本机独立模式」时，同样能自动拉起本机 sidecar 无缝接管。

### 议题 3：系统托盘右键实用功能扩展

拟在 `src-tauri/src/tray.rs` 重整托盘菜单结构（兼顾日常高频与故障自救）：

```text
显示 / 隐藏主窗口
切换迷你模式
锁定 / 解锁桌面歌词
────────────────────
播放 / 暂停
上一首
下一首
────────────────────
刷新界面（重载 WebView）       ← 原生 window.reload()，解救白屏/卡死
重新连接 / 切回本机模式        ← 远端断连或配置卡死时一键脱离
重启 Melo                     ← 优雅停 sidecar 后 app.restart()
────────────────────
打开配置目录                   ← 打开 <config_dir>/melo（含 desktop.json）
打开开发者工具（可选）         ← 便于随时排障（需确认是否默认常驻或仅调试）
────────────────────
退出 Melo
```

## 已拍板决策与验收项

- [x] **macOS ATS**：新增 `src-tauri/Info.plist` 开启 `NSAllowsArbitraryLoads` / `NSAllowsArbitraryLoadsInWebContent` / `NSAllowsLocalNetworking`，确保局域网与 Tailscale HTTP 自托管服务端在 `WKWebView` 中稳定可连。
- [x] **远端模式 Sidecar 按需启停**：启动处于 `remote` 模式时不拉起本机 sidecar；切换 `Local → Remote` 自动优雅关闭壳托管的 sidecar（保留外部 daemon）；切换 `Remote → Local` 按需异步拉起并等待就绪。
- [x] **首屏防卡死与逃生舱**：将 `<DesktopRuntimeBridge />` 移出 `<AuthGate>` 外层；`AuthGate` 桌面端先同步 `desktop.json` 配置、加 3s `AbortController` 硬超时与 `networkMode: 'always'`，超时或网络异常直接放行进入主界面，慢连接 >1.2s 与 401 登录页均提供「跳过进入主界面/设置」出口；`AppErrorBoundary` 补充原生「切回本机模式」与「重启 Melo」恢复按钮。
- [x] **系统托盘右键实用菜单**：一级菜单新增「刷新界面」「重启 Melo」与「排障与工具 ▸」二级子菜单（含「切回本机独立模式」「打开设置与连接诊断」「打开配置目录」「检查更新」「打开 / 关闭开发者工具」）。
- [x] **自动化测试与真机验收**：`src-tauri` 16/16 单测与 Clippy 0 警告、`apps/web` 48 文件 / 162 用例与 TypeScript / Biome 全绿，并推送至 MacBook Air 实机验证 `Info.plist` ATS 与远端模式零 sidecar 进程。

## Scope（拟定）

- `src-tauri/Info.plist` & `src-tauri/tauri.conf.json`
- `src-tauri/src/lib.rs`、`src-tauri/src/daemon.rs`、`src-tauri/src/commands.rs`、`src-tauri/src/tray.rs`
- `apps/web/src/features/auth/AuthGate.tsx`
- `apps/web/src/desktop/DesktopRuntimeBridge.tsx`、`apps/web/src/desktop/bridge.ts`、`apps/web/src/App.tsx`
- `apps/web/src/components/AppErrorBoundary.tsx`
