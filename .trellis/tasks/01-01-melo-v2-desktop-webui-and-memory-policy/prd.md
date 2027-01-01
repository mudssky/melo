# 桌面端 WebUI 模式与多档 WebView 内存治理策略

## Goal

利用 Melo 前后端分离与 `melo daemon` 内嵌完整 WebUI 的天然优势，为 Tauri 桌面端补齐可配置的 **WebView 生命周期与内存策略** 及 **纯 WebUI 托盘模式**，让用户在“秒开沉浸桌面体验”与“极低后台内存驻留”之间自由切换。

## 4 档可配置窗口 / 内存策略（`DesktopWindowMemoryPolicy`）

1. **`hide_to_tray`（常驻秒开，默认）**
   - 关闭主窗口仅执行 `window.hide()`，保留 WebView 实例，点击托盘零延迟恢复且不丢页面临时状态。
2. **`idle_destroy_webview`（闲置自动释放 WebView）**
   - 主窗口隐藏到托盘后开始计时，超过可配置阈值（如 5 / 15 / 30 分钟）自动销毁主 WebView 释放渲染进程；下次从托盘打开时按需重建主窗口并恢复上次窗口几何尺寸。
3. **`destroy_on_close`（关闭即释放 WebView）**
   - 点击主窗口关闭按钮直接销毁主 WebView，仅保留轻量 Rust 壳进程 + 托盘 + 后台播放引擎（及本地模式下的 sidecar）。
4. **`webui_tray_only`（纯 WebUI 无头托盘模式）**
   - 启动时不创建主 WebView（或从托盘菜单一键切换进入，立即销毁现有主 WebView）；
   - 点击托盘「在浏览器打开 WebUI」直接用系统默认浏览器打开当前服务端 WebUI（本地模式打开本机 `melo daemon` 地址；远端模式打开当前远端 Profile 地址）；
   - 托盘随时提供「切换回桌面窗口模式」，一键重建主窗口。

## 关键架构护栏与交互细节

- **销毁 WebView 后播控不断链**：
  - 依赖 T1 落地桌面端原生播放会话（或在本地/远端模式下由服务端播放队列托底），确保无主 WebView 时自动切歌、托盘上/下一首、全局媒体键与系统媒体中心（NowPlaying / SMTC / MPRIS）均正常工作。
- **浏览器 `<audio>` 兜底保护**：
  - 若用户当前出声通道选的是「本地浏览器 `<audio>`」，在触发销毁主 WebView 前需显式提醒或降级为仅隐藏（避免把正在出声的 `<audio>` 节点直接杀掉导致音乐中断）。
- **按需释放桌面歌词窗**：
  - 销毁主 WebView 时独立透明桌面歌词窗可保持运行（若由 Rust 播放会话同步进度）或提供“进入 WebUI 模式时同步关闭歌词窗”选项。
- **零窗口托盘保活**：
  - 当策略为 `webui_tray_only`，或开启 `close_to_tray` 且策略为 `idle_destroy_webview` / `destroy_on_close` 时，销毁最后一个主窗口触发 `RunEvent::ExitRequested` 时须阻止进程退出（`api.prevent_exit()`），且不得误停本机托管的 sidecar daemon；仅在显式退出（`prefs.is_quitting()`）或关闭托盘驻留时才真正退出并关闭 sidecar。
- **实测验收**：
  - 落地验收时在真实主机（macOS / Linux / Windows）上实测对比常驻隐藏态 vs WebView 销毁态的进程列表与实际内存占用（RSS），记录实测结果，不臆测收益数值。

---

## 配置结构与 IPC 契约

### 1. `DesktopPrefs` 扩展字段（`desktop.json`，完全向后兼容 `#[serde(default)]`）

| 字段 | Rust 类型 | 默认值 | 约束说明 |
| --- | --- | --- | --- |
| `close_to_tray` | `bool` | `true` | 向后兼容保留；关闭时直接退出应用，不拦截关闭请求 |
| `window_memory_policy` | `DesktopWindowMemoryPolicy` | `hide_to_tray` | 枚举：`hide_to_tray` / `idle_destroy_webview` / `destroy_on_close` / `webui_tray_only` |
| `idle_destroy_minutes` | `u32` | `15` | 闲置自动销毁倒计时（分钟），落盘与加载均夹紧到 `[1, 240]` |
| `close_lyrics_on_webui_mode` | `bool` | `false` | 切入 WebUI 省内存模式时是否同步关闭独立桌面歌词窗 |

### 2. 新增 Tauri IPC 命令（`tauri-specta` 强类型导出）

| 命令名 | 参数 | 返回值 | 行为说明 |
| --- | --- | --- | --- |
| `desktop_set_window_memory_policy` | `policy: DesktopWindowMemoryPolicy`, `idle_destroy_minutes: Option<u32>`, `close_lyrics_on_webui_mode: Option<bool>` | `Result<DesktopPrefs, String>` | 原子更新并持久化内存策略；切离 `idle_destroy_webview` 时取消挂起的闲置倒计时 |
| `desktop_open_webui_in_browser` | 无 | `Result<String, String>` | 通过 `resolve_active_webui_url` 解析本地 daemon 或远端 Profile 地址，调用系统浏览器打开 |
| `desktop_enter_webui_tray_mode` | `open_browser: bool` | `Result<DesktopPrefs, String>` | 切换为 `webui_tray_only`；若浏览器 `<audio>` 未播放则保存 bounds 并销毁主 WebView，按需关闭桌面歌词窗并打开浏览器 WebUI |
| `desktop_restore_desktop_window` | 无 | `Result<DesktopPrefs, String>` | 若当前为 `webui_tray_only` 则恢复为 `hide_to_tray`，并调用 `ensure_main_window` 按需重建或聚焦主窗口 |
| `desktop_set_browser_audio_active` | `active: bool` | `()` | 前端 `DesktopRuntimeBridge` 根据 `outputTarget === 'browser' && isPlaying` 实时上报，供 Rust 层避免销毁正在出声的 WebView |

### 3. 托盘菜单与无主窗口播控契约

- 托盘菜单新增：「在浏览器打开 WebUI」「进入 WebUI 省内存模式」「切换回桌面窗口模式」。
- 托盘左键单击：
  - 主窗口存在：可见则按策略隐藏（`idle_destroy_webview` 同步武装倒计时）；隐藏/最小化则取消倒计时并恢复聚焦。
  - 主窗口已销毁：若策略为 `webui_tray_only`，直接在系统浏览器打开 WebUI；其余策略按需重建主窗口并恢复保存的几何位置。
- 无主窗口播控路由：托盘播控、全局媒体键、OS 媒体中心（SMTC / MPRIS / NowPlaying）均走统一分派；主窗口不存在时自动通过活跃服务端 `/api/player/{toggle,play,pause,stop,next,prev}` 续接播控（后续 T1 合并后可无痛接入 `NativePlayerState`），不 panic、不丢指令。

---

## 验收清单

- [x] `DesktopWindowMemoryPolicy` 4 档枚举与 `DesktopPrefs` 新字段（含旧版 `desktop.json` 兼容与 `[1, 240]` 边界夹紧）单元测试通过
- [x] 主窗口 `CloseRequested` 决策、浏览器 `<audio>` 保护降级、闲置计时器武装/取消、零窗口托盘保活、`resolve_active_webui_url` 与无主窗口播控路由单元测试通过
- [x] 启停与动态重建链路：`WebuiTrayOnly` 启动不展示主窗口、`ensure_main_window` 按需重建并恢复夹紧后的 `main_bounds`、托盘菜单新增 WebUI 入口
- [x] `tauri-specta` TypeScript 绑定重新导出，前端 `bridge.ts`、`DesktopRuntimeBridge.tsx`（浏览器音频活跃上报与降级提示）、设置面板「窗口与内存治理策略」卡片落地并通过 Vitest 单测
- [x] 代码格式、Clippy、Rust 单测、前端 Vitest、TypeScript 类型检查与 Lint 全量通过

### 实机观测说明

- 当前开发验证主机为无头 Linux 环境，尚无法启动图形桌面 WebView 采集常驻隐藏态 vs 销毁态 RSS 对比；待后续推送到 macOS / Windows / 桌面 Linux 真机后补测并如实记录进程列表与 RSS 数值。
