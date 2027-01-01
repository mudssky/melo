# 桌面端独立透明悬浮歌词窗全面接管与体验打磨

## Goal

桌面端（Tauri v2）统一将所有“悬浮歌词 / 桌面歌词”入口切换至独立透明穿透原生窗口（`desktop-lyrics`），彻底替代 WebView 内 DOM 浮层；同时补齐 60fps 逐字卡拉 OK 扫色与译文展示、窗口位置与尺寸持久化及多屏越界保护、穿透锁双向同步提示、托盘/窗口关闭状态联动与跨平台渲染细节，同时保持 Web 浏览器端原有页内悬浮条与 Document/Video PiP 行为 100% 不变。

---

## 一、架构设计与职责边界

### 1.1 Web vs Desktop 双轨路由

| 运行环境 | 触发入口 | 承载载体 | 状态真源 |
| --- | --- | --- | --- |
| **Tauri 桌面端（`isTauriDesktop() === true`）** | 顶栏歌词按钮、底部 `PlayerBar`「词」、沉浸播放页 `ImmersiveTransportBar`「词」、迷你胶囊歌词按钮、命令面板 `⌘K`、系统托盘菜单 | 独立透明置顶原生窗 `desktop-lyrics`（按需创建、关闭即销毁），**永不挂载** WebView 内 `<FloatingLyrics />` | Rust `DesktopWindowState`（经 `DesktopLyricsStateEvent` 与 `desktop_window_state` 双向同步至前端 `useDesktopOfflineStore`） |
| **Web 浏览器（`isTauriDesktop() === false`）** | `PlayerBar`「词」、`ImmersiveTransportBar`「词」、命令面板 `⌘K` | 页内可拖拽/缩放 `<FloatingLyrics />` + 浏览器原生 Document PiP / Video PiP | 前端 `usePlayerStore.floatingLyricsOpen`（持久化至 `localStorage`） |

### 1.2 Rust 原生窗口生命周期与持久化（`src-tauri`）

1. **配置持久化（`src-tauri/src/config.rs`）**
   - `DesktopPrefs` 新增 `#[serde(default)] pub lyrics_bounds: Option<WindowBounds>`，保留原有 `lyrics_position: Option<WindowPosition>` 以兼容历史 `desktop.json`。
   - `DesktopPrefsState::save_lyrics_bounds(bounds)` 原子持久化完整尺寸与坐标，并同步更新 `lyrics_position`。

2. **默认落位与多屏越界恢复（`src-tauri/src/window_mode.rs`）**
   - 尺寸约束常量：最小 `360×84`、最大 `1400×360`、默认 `560×112`（逻辑像素）。
   - 纯函数 `clamp_lyrics_size(w, h)`、`default_lyrics_bounds(monitors)`、`resolve_lyrics_window_bounds(saved_bounds, saved_position, monitors)`：
     - 存在 `lyrics_bounds` 时夹紧尺寸与多屏安全坐标；
     - 仅存在历史 `lyrics_position` 时套用默认尺寸并夹紧坐标；
     - 首次打开无历史记录时，默认水平居中落位于主显示器底部上方（预留任务栏/Dock 安全边距）。
   - 跨平台窗口构建参数：`resizable(true)`、`min_inner_size(360, 84)`、`max_inner_size(1400, 360)`、`decorations(false)`、`transparent(true)`、`always_on_top(true)`、`skip_taskbar(true)`、`shadow(false)`。
   - 物理坐标 + 逻辑尺寸分离：位置以 `PhysicalPosition` 匹配 `available_monitors()`，尺寸经 `scale_factor` 换算为逻辑像素保存并以 `LogicalSize` 恢复，避免 HiDPI 屏幕重复开关导致尺寸漂移。

3. **窗口事件监听与三端状态联动（`window_mode.rs` + `tray.rs`）**
   - 为 `desktop-lyrics` 挂载 `on_window_event`：
     - `WindowEvent::Moved` / `WindowEvent::Resized`：实时更新最新合法几何缓存并节流写入 `desktop.json`；
     - `WindowEvent::CloseRequested` / `WindowEvent::Destroyed`：无条件落盘最后合法 `lyrics_bounds`，将 `DesktopWindowState` 重置为 `desktop_lyrics_open = false, desktop_lyrics_locked = false`，并广播 `DesktopLyricsStateEvent` + `DesktopLyricsLockEvent`，确保主窗按钮、沉浸页按钮、迷你胶囊按钮瞬时回落。
   - 系统托盘新增「显示 / 隐藏桌面歌词」菜单项；点击「锁定 / 解锁桌面歌词」仅在歌词窗开启时切换穿透锁并同步广播 `DesktopLyricsStateEvent`。

---

## 二、IPC 与事件契约增量

### 2.1 `DesktopLyricWord`（`src-tauri/src/events.rs`）

```rust
pub struct DesktopLyricWord {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub text: String,
}
```

### 2.2 `DesktopLyricsSyncEvent` 向后兼容扩展（全部新增字段带 `#[serde(default)]`）

- 保留原有字段：`title`、`artist`、`primary_line`、`secondary_line`、`synced`、`is_playing`、`lyrics_font_family`、`lyrics_font_id`、`lyrics_font_weight`
- 新增字段：
  - `position_seconds: f64`（发射快照时刻的精确播放秒数，作为独立窗本地 rAF 时钟锚点）
  - `line_start_seconds: Option<f64>`
  - `line_end_seconds: Option<f64>`
  - `translated_line: Option<String>`（双语译文行）
  - `words: Vec<DesktopLyricWord>`（逐字/逐词时间切片，支持真实逐字与平滑估算）

### 2.3 `DesktopLyricsStateEvent`（新增，注册至 `tauri-specta`）

```rust
pub struct DesktopLyricsStateEvent {
    pub open: bool,
    pub locked: bool,
}
```

触发时机：`set_desktop_lyrics_open`、`set_desktop_lyrics_locked`、托盘切换、以及 `desktop-lyrics` 窗口关闭/销毁时统一广播。

### 2.4 前端桥接增量（`apps/web/src/desktop/bridge.ts`）

- 新增 `getDesktopWindowState()`：封装 `commands.desktopWindowState()`，用于主窗挂载与独立歌词窗挂载时冷启动状态对齐。
- 新增 `subscribeDesktopLyricsState()`：订阅 `events.desktopLyricsStateEvent`。

---

## 三、前端独立窗与 60fps 逐字扫色体验

1. **主窗推流增强（`DesktopRuntimeBridge.tsx`）**
   - 启动时调用 `getDesktopWindowState()` 对齐 `miniMode`、`desktopLyricsOpen`、`desktopLyricsLocked`，并订阅 `DesktopLyricsStateEvent`。
   - 复用 `useRichSongLyrics` + `buildDesktopLyricsSyncPayload()` 构造包含 `words`、`translated_line` 与 `getLivePlaybackSeconds` 精确锚点的富歌词快照。
   - 在 `desktopLyricsOpen` 由 `false -> true` 时立即推送首帧快照并附带短暂阶梯重试（如 150ms / 450ms / 900ms），保证新创建 WebView 挂载完毕即可立刻显示当前歌词而无需等待下一句切换。
   - 播放中按歌词切行、播停切换、曲目/字体变更、大幅 Seek（`>0.35s`）与周期性校时（~1.5s）推流，避免 60Hz IPC 风暴。

2. **独立窗口 60fps 逐字扫色与交互打磨（`DesktopLyricsWindow.tsx` + `FloatingLyricsSurface.tsx`）**
   - 本地 `requestAnimationFrame` 时钟插值（`computeInterpolatedLyricTime`）：在 `payload.is_playing && payload.synced && payload.words.length > 0` 时基于锚点时间平滑推进 `liveTimeSeconds`，驱动 `<AnimatedLyricLine />` 实现 60fps 逐字扫色。
   - 优雅展示 `translated_line`（译文行）与 `secondary_line`（双行模式下一句预览）。
   - 将 `twoLine` 与 `fontSize` 持久化到 `localStorage`（`melo.v2.desktopLyrics.pref`）。
   - 未锁定时提供可拖拽区域（`data-tauri-drag-region`）与悬停极简工具条（拖拽柄、上一首/播停/下一首、字号 -/+、单双行切换、穿透锁、关闭）。
   - 锁定穿透后彻底隐藏交互控件与边框背景（纯高对比描边/阴影歌词直浮桌面），并在 `false -> true` 切换瞬间展示短暂无打扰浮标提示「已锁定穿透 · 可从主窗口或托盘菜单解锁」（约 2.8 秒后自动淡出）。

3. **主窗按钮穿透锁状态可视化**
   - `PlayerBar`、`ImmersiveTransportBar`、`CommandPalette`、`App` 顶栏统一接入 `useLyricsOverlayControl()`。
   - 桌面端开启且锁定穿透时，按钮明确展示锁定态徽标与提示，并提供一键解锁入口。

---

## 四、验收清单

- [x] `DesktopPrefs.lyrics_bounds` 持久化与历史 `desktop.json` 兼容（含 Rust 单元测试）
- [x] `desktop-lyrics` 窗口默认居中底部落位、尺寸夹紧（`360×84` ~ `1400×360`）、多屏断开恢复（含 Rust 单元测试）
- [x] `desktop-lyrics` 移动/缩放/关闭时保存 `lyrics_bounds`，关闭/销毁时重置状态并广播 `DesktopLyricsStateEvent`
- [x] `DesktopLyricsSyncEvent` 扩展字段与 `DesktopLyricsStateEvent` 通过 `tauri-specta` 导出至 `apps/web/src/desktop/bindings.ts`
- [x] 桌面端所有歌词开关入口统一控制独立 `desktop-lyrics` 窗口，永不挂载 `<FloatingLyrics />`；Web 端行为 100% 保持不变
- [x] 独立桌面歌词窗实现 60fps 逐字扫色、译文显示、`twoLine`/`fontSize` 持久化与穿透锁提示
- [x] Vitest 单测覆盖 Web vs Desktop 路由、富歌词快照构造与本地时钟插值、`DesktopLyricsWindow` 渲染与锁定提示
- [x] 全部质量门禁通过：`cargo fmt`、`cargo clippy`、`cargo test`、`pnpm --filter @melo/web test`、`pnpm typecheck`、`pnpm lint:ts`
