# 桌面端窗口交互修复与音频输出浮窗语义收敛

## 背景

在桌面端 `v2.5.1` 真机实测中发现 4 项影响日常听歌观感与操作直觉的问题：

1. **迷你胶囊窗**：无法拖动、圆角外侧露出暖白矩形背景与细框、缺少贴靠屏幕右边缘自动隐藏及鼠标滑过自动移出的功能。
2. **独立桌面悬浮歌词窗**：存在暖白矩形底色区域、无法拖动位置。
3. **主窗口顶部标题栏（macOS）**：原生标题栏呈完全透明状态，直接透出背后桌面/其他应用窗口，与下方实底内容区产生明显视觉割裂。
4. **音频与流式输出浮窗**：
   - 本机原生引擎直出（尤其是本地模式或命中本地离线缓存）时，界面仍展示「流媒体音质」档位，与「本机直出无流媒体概念」的心智冲突；
   - 标题右侧显示 `OPUS 流式就绪` 而下方档位卡片却写 `MP3 128k/192k/320k`，文案自相矛盾；
   - 「输出规格」标签折行成两行（`输出规 / 格`）且采样率输出信息被截断。

---

## 一、根因定位

### 1. 迷你胶囊窗 & 桌面歌词窗无法拖动

- `src-tauri/capabilities/default.json` 仅授予 `"core:default"`；在 Tauri v2 中，`"core:default"` **不包含** `"core:window:allow-start-dragging"` 与 `"core:window:allow-start-resize-dragging"`，导致 `data-tauri-drag-region` 被权限系统静默拦截。
- 此外，`data-tauri-drag-region` 仅在直接点击带属性节点时触发，子节点（歌名/歌词文字）易遮挡拖拽；同时 macOS 原生系统拖拽会吞掉 DOM `mouseup`，仅靠前端 `window.mouseup` 触发 `snapDesktopMiniWindow()` 不可靠，需由 Rust `WindowEvent::Moved` 防抖兜底。

### 2. 迷你胶囊窗 & 桌面歌词窗出现暖白矩形区域

- `apps/web/src/styles/tokens.css` 对 `html, body, #root` 统一设置了 `background: var(--bg-canvas)`（浅色主题为 `#f6f5f1`）：
  - `DesktopLyricsWindow.tsx` 仅清空了 `documentElement` 与 `body`，遗漏了 `#root`；
  - `MiniPlayer.tsx` 进入迷你态时未清空 `html/body/#root` 背景；
- `src-tauri/src/window_mode.rs` 的 `enter_mini_mode` 未调用 `window.set_shadow(false)`（退出时恢复 `true`），导致无边框胶囊窗口在 macOS 上仍带一圈矩形系统阴影边框。

### 3. macOS 主窗口顶部标题栏透明割裂

- `src-tauri/tauri.conf.json` 与 `ensure_main_window` 为主窗口配置了 `"transparent": true`（初衷是让主窗口单 WebView 原地变形为迷你胶囊时保留圆角透明），且硬编码 `"theme": "Dark"`。
- 在标准标题栏模式下开启 `transparent: true`，macOS `NSWindow` 会让原生标题栏背后完全透明，而 WebView 内容区从标题栏下沿开始绘制实底界面，导致红绿灯与 `Melo` 悬空在透明背景上。

### 4. 音频浮窗中「本机直出」与「流媒体音质」混杂

- `AudioStatusPopover.tsx:480` 当前对 `outputTarget === 'browser' || outputTarget === 'desktop-native'` 一律展示「流媒体音质」四档选择器，未区分：
  - **本地模式 + 原生引擎直出**：本机硬盘直读，无网络流媒体与转码概念；
  - **远端模式 + 命中本地离线缓存**：当前播的是本地已缓存文件，不走流媒体转码；
  - **远端模式 + 原生引擎在线拉流**：确有跨网络拉流，但需明确是「远端在线拉流音质」还是收敛到设置页；
  - **浏览器播放（`browser`）**：始终经 HTTP `<audio>` 拉流，需要流媒体音质切换。
- `AudioPlaybackBridge.tsx:222` 在本地模式 + 原生引擎下也未强制锁定 `original`（若此前选过低码率会误触发本机转码）。
- `AudioStatusPopover.tsx:500` 用服务端默认格式拼 `OPUS 流式就绪`，但第 510 行给 `desktop-native` 写死了 `'mp3'`，导致上下格式文案打架。
- `AudioStatusPopover.tsx:460` 的 `输出规格` 缺少 `shrink-0 whitespace-nowrap`，且 320px 宽下完整链路文案溢出截断。

---

## 二、待讨论确认的设计决策

### 决策 1：macOS 主窗口标题栏优化方向（关联迷你胶囊形态）

- **方案 A（一体化无割裂顶栏 `Overlay`，保持单 WebView）**
  - macOS 上为 `main` 启用 `titleBarStyle: "Overlay"` + `hiddenTitle: true`（并移除强制 `"theme": "Dark"`），WebView 延伸覆盖到红绿灯正下方；
  - 前端在 macOS 桌面主窗左上角为红绿灯预留安全区，顶栏实底与侧栏自然融合、支持原生拖动（类似 Apple Music / Spotify）；
  - 仍保留单 WebView 原地切迷你胶囊的低内存架构（切入迷你态开启透明背景 + 关闭窗口阴影）。
- **方案 B（标准不透明原生标题栏 + 迷你胶囊独立透明小窗）**
  - 主窗口彻底改为 `transparent: false` 并移除硬编码暗色主题，回归标准实底原生 macOS 标题栏（零透明副作用、跟随浅/深色自动协调）；
  - 迷你胶囊改为按需创建的独立透明无边框窗口（`mini-player`，进入迷你态隐藏主窗、关闭/还原即销毁小窗），彻底隔离主窗与透明悬浮窗的窗口属性。

### 决策 2：迷你胶囊贴边自动隐藏与悬停滑出细节

- **触发边缘**：仅右边缘贴靠自动隐藏，还是左/右两侧边缘均可贴边隐藏？
- **隐藏形态**：贴边后延迟 ~350ms 自动滑出屏幕，右侧保留约 `12–16px` 宽的呼出窄条（带柔和边框/律动指示），鼠标移入即平滑滑出完整 `340×68` 胶囊；展开播放列表或拖离边缘时自动取消隐藏。

### 决策 3：音频浮窗中「流媒体音质」的出现边界

- **本地模式 + 原生引擎直出**：完全隐藏「流媒体音质」，且底层强制 `original` 原档直读；标题动态收敛为「音频输出状态」。
- **远端主机扬声器（`remote-daemon`）**：保持隐藏「流媒体音质」。
- **浏览器播放（`browser`）**：完整保留「流媒体音质」四档切换与实时信号链路。
- **待确认边界——远端模式 + 桌面原生引擎（`remote` + `desktop-native`）**：
  - **选项 3A（推荐）**：远端模式下仅当需要在线拉流时展示并更名为「**远端拉流音质**」（格式文案与实际拉流格式严格一致）；若当前曲目已命中本地离线缓存，则弱化/折叠并提示「当前播放本地离线缓存（原档），流式音质仅对未缓存曲目生效」。
  - **选项 3B（更克制）**：只要是桌面原生引擎（无论本地还是远端），音频浮窗中一律不显示「流媒体音质」；远端弱网省流/缓存转码统一收口到设置页的「远端与离线缓存」中配置，浮窗仅聚焦声卡设备、独占直出、采样率规格与离线缓存命中/固定状态。

---

## 三、修复与验收清单

- [x] 权限与拖拽：`capabilities/default.json` 补齐 `core:window:allow-start-dragging` 等必要权限，迷你胶囊与桌面歌词窗非交互区域支持顺滑原生拖拽。
- [x] 真透明无白角：统一 `data-transparent-window="true"` 清空 `html, body, #root` 背景，迷你窗与歌词窗禁用系统矩形阴影并设置透明 WebView 底色。
- [x] 主窗口标题栏：macOS 启用一体化 `Overlay` + `hiddenTitle` 顶栏（红绿灯融入侧栏顶部，顶栏空白可拖拽与双击最大化）；Windows/Linux 无系统边框并在 TopBar 右侧自绘窗控按钮。
- [x] 迷你胶囊贴边隐藏：实现仅右边缘贴边自动隐藏（18px 露出把手）、鼠标滑过立即呼出与拖离解除，补充 DPI/多屏 Rust 单测与 Vitest 单测。
- [x] 音频浮窗语义与排版：本地模式原生直出隐藏流媒体音质并强制无损原档；远端模式保留「远端拉流音质」、统一 `MP3 流式就绪` 徽标与按钮文案、修复「输出规格」折行与截断。
- [x] 真机验证：已部署至 macOS 实机并由用户验收通过（一体化 Overlay 顶栏、迷你胶囊 340×68 与右贴边自动隐藏/呼出、桌面歌词真透明与全表面拖拽、音频浮窗排版均正常）。
