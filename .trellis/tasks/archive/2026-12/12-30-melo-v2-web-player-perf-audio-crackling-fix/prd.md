# Web 播放页 60fps 性能治理、macOS 音频噪点修复与防白屏兜底

## Goal

根治 MacBook Web 端打开沉浸播放页后出现的「音频喇叭噪点」「播放列表滚动闪白」以及「热部署后懒加载分包失效导致整页白屏」三个线上问题，全面降低播放页 CPU/GPU 渲染开销并加固音频缓冲与前端容错边界。

> **排期依赖**：当前 `12-30-melo-v2-code-simplify-round2` 正在进行全仓第二轮代码简化与巨石文件拆分，本任务先停留在 `planning` 阶段，待该重构分支合入 `master` 后再开工实施，避免并发修改同一批前端文件产生冲突。

## 问题现象与排查根因（2026-12-30 实测确认）

### 1. 打开沉浸播放页后 MacBook 出现音频噪点 + 滚动播放列表闪白（关闭播放页后两者同时消失）

通过源码核对与真机现象交叉验证，**确认非 MacBook 硬件故障，系播放页渲染性能瓶颈叠加低缓冲 Web Audio 引发**：

- **根因 A：60fps `setState` 挂在顶层大组件，导致整页每秒全树重渲染 60 次**
  - `apps/web/src/features/player/ImmersivePlayer.tsx:214` 直接在 1,100+ 行的 `ImmersivePlayer` 顶层调用 `useLivePlaybackTime()`；
  - `apps/web/src/features/player/FloatingLyrics.tsx:361` 存在同款顶层 60fps `useLivePlaybackTime()` 调用；
  - 播放时每 16ms 触发一次整棵 `ImmersivePlayer` 树（黑胶唱机、封面 `backdropFilter: blur(20px)`、几十至上百行带 CSS `filter: blur(...)` 的歌词按钮与频谱容器）全量 React render/diff，而实际上仅「当前激活且含逐字时间戳的那 1 行」需要 60fps 推进扫色。
- **根因 B：频谱 Canvas 每帧触发强制同步布局回流（Layout Thrashing）与引用不稳定**
  - `apps/web/src/features/player/AudioSpectrumCanvas.tsx:118` 在 60fps `renderFrame` 内每帧调用 `host.getBoundingClientRect()`，与 React 每帧 DOM 更新交织造成强制同步回流；
  - `apps/web/src/features/player/ImmersivePlayer.tsx:276-281` 在 `retro-tape` 皮肤下每次渲染返回新数组字面量 `['#f0a858', '#d97a41', '#f6cf8a']`，触发 `AudioSpectrumCanvas` 的 `useEffect(..., [colors])` 每秒拆建 60 次 rAF 循环。
- **根因 C：Web Audio `AudioContext` 默认低延迟缓冲，在 macOS CoreAudio 下易欠载爆音**
  - `apps/web/src/features/player/audioAnalyser.ts:156` 调用 `new AudioCtx()` 未指定 `{ latencyHint: 'playback' }`，默认使用低延迟交互模式（`'interactive'`，极小缓冲区）；
  - 播放页开启后，60fps 整树重渲染 + 强制回流 + 多层 `blur`/`backdrop-blur` 合成负载拉高，macOS CoreAudio 出现 buffer underrun，表现为明显的喇叭噼啪/滋滋电流噪点；关闭播放页后 rAF 停止、负载骤降，噪点立即消失。
- **根因 D：抽屉叠加在 60fps 播放页上方，虚拟滚动来不及响应**
  - `apps/web/src/features/player/PlaylistDrawer.tsx:28-33` 虚拟列表 `overscan` 仅 8 行；当 `DrawerShell`（带 `backdrop-blur-[2px]`）盖在每 16ms 重绘的 `ImmersivePlayer` 之上时，主线程与 GPU 合成瓦片被占满，MacBook 触控板快速滚动时新行渲染排队，出现「先闪白/空白一小会儿再加载出来」的现象。

### 2. 热部署后点击「查重 / 路径整理」整页白屏闪退（清浏览器缓存后恢复）

- **根因 E：无全局 ErrorBoundary 且未处理 Vite 懒加载分包失效**
  - 服务端热部署新单二进制后，Vite 构建产物 hash 变更；浏览器若停留在旧页面或缓存了旧入口，点击懒加载弹窗 `lazy(() => import('./LibraryMaintenanceModal'))` 时请求旧 hash chunk 返回 404；
  - `apps/web/src/main.tsx` 缺少全局 `ErrorBoundary` 与 `vite:preloadError` 监听，导致 React 直接卸载根节点呈现彻底白屏。
- **根因 F：查重工作台 DOM 体积偏大**
  - `apps/web/src/features/library/DuplicatesWorkspacePanel.tsx:904` 直接 `filteredGroups.map(...)` 平铺渲染全部分组；实测 127 组 / 254 首重复曲目时单弹窗 HTML 达 **1.52 MB**，加剧页面切换卡顿。

## 拟定修复方案

1. **播放页与悬浮歌词渲染隔离（消除 60fps 全树重渲染）**：
   - 将 `ImmersivePlayer` 顶层时间订阅收敛为低频行切换（仅在 `activeLyricIdx` 变化或暂停/Seek 时更新，不再每帧触发整个播放页重渲染）；
   - 将 60fps 实时进度下沉到**仅当前激活且包含逐字时间戳的单个 `AnimatedLyricLine`**（或独立极轻量子组件），对非激活歌词行使用 `React.memo` 隔离；同步治理 `FloatingLyrics.tsx`；
   - `AudioSpectrumCanvas` 改用 `ResizeObserver` 缓存容器宽高，彻底移除 `renderFrame` 中的每帧 `getBoundingClientRect()`；用 `useMemo` / 常量稳定 `spectrumColors` 引用；
   - 当 `playlistDrawerOpen` 或 `skinDrawerOpen` 打开时，自动暂停背后沉浸页的频谱 rAF 重绘；
   - `PlaylistDrawer` 将 `overscan` 从 8 提升至 24，并优化滚动容器合成层（`contain` / 避免抽屉打开时对背后 60fps 动态层反复 `backdrop-blur`）。
2. **加固 Web Audio 播放缓冲（修复 macOS CoreAudio 噪点）**：
   - `apps/web/src/features/player/audioAnalyser.ts` 创建 `AudioContext` 时显式传入 `{ latencyHint: 'playback' }`；
   - 确认频谱设为 `none` 时不触发 `createMediaElementSource` 劫持 `<audio>`，并在需要时提供可观测的播放链路降级保护。
3. **全局防白屏兜底与查重分页轻量化**：
   - 在 `apps/web/src/main.tsx` 接入全局 `AppErrorBoundary`（渲染异常时展示可恢复卡片与一键刷新按钮，杜绝白屏）及 `window.addEventListener('vite:preloadError', ...)`（带 sessionStorage 防死循环标记的一次性自动刷新）；
   - `DuplicatesWorkspacePanel.tsx` 为重复分组列表增加分页（默认每页 20 组）或按需加载，显著压缩初始 DOM 规模。

## Acceptance Criteria

- [x] `ImmersivePlayer` 与 `FloatingLyrics` 播放期间不再以 60fps 重渲染顶层组件树，仅当前激活逐字歌词行局部更新；`AudioSpectrumCanvas` 消除每帧 `getBoundingClientRect()` 强制回流并稳定 `colors` 引用
- [x] `audioAnalyser.ts` 启用 `{ latencyHint: 'playback' }`，在 MacBook 浏览器打开沉浸播放页（含频谱与逐字歌词）连续播放无喇叭噼啪/电流噪点（已部署并在 MacBook 真机确认噪点消失）
- [x] 在沉浸播放页打开播放列表抽屉并快速上下滚动，无空白/白屏闪烁现象（虚拟列表 `overscan` 提升至 24 并隔离合成层与关闭双层模糊，同时放开抽屉开启时的频谱律动）
- [x] `main.tsx` 落地全局 `ErrorBoundary` 与 `vite:preloadError` 一次性自动刷新兜底（含防刷新死循环单测）；`DuplicatesWorkspacePanel` 落地分组分页（每页 20 组），大幅降低初始 DOM 节点数
- [x] 补齐相关单测并通过 `pnpm qa` 与 `pnpm web:build`

## 交付与验证记录

- **实施分支与提交**：`fix/web-player-perf-audio-crackling` 已合入 `master`（`675a229` + 追加优化 `e2e4b1f`）
- **核心改动**：
  - `apps/web/src/features/player/audioAnalyser.ts`：新增 `createPlaybackAudioContext()`，显式传入 `{ latencyHint: 'playback' }` 提升 macOS CoreAudio 抗欠载缓冲余量（旧环境自动回退无参构造）；
  - `apps/web/src/features/player/AudioSpectrumCanvas.tsx` & `resolveImmersiveTheme.ts`：使用 `ResizeObserver` + `resize` 缓存画布尺寸彻底移除 `renderFrame` 每帧 `getBoundingClientRect()`；监听 `document.visibilitychange` 在标签页切后台时自动暂停 rAF；通过 `colorsRef` 与模块常量 `RETRO_TAPE_SPECTRUM_COLORS` 稳定色板引用；
  - `apps/web/src/features/player/AnimatedLyricLine.tsx`、`ImmersivePlayer.tsx`、`ImmersiveLyricsStage.tsx`、`ImmersiveArtworkStage.tsx`、`FloatingLyrics.tsx`、`FloatingLyricsSurface.tsx`：新增低频 `useActiveLyricIndex`（仅在歌词切行时更新 state），将 60fps `useLivePlaybackTime` 隔离到仅当前激活逐字单行的 `LiveWordSequence` 内部；用 `React.memo` 隔离歌词舞台、单行歌词与唱机舞台，量化 `tonearmAngle` 至 0.1°；移除近不透明唱机机身上的冗余 `backdropFilter: blur(20px)`；Video PiP 改为直接 rAF 绘制离屏 Canvas（零 React `setState`）；保留打开抽屉时的频谱自然律动；
  - `apps/web/src/features/player/AudioPlaybackBridge.tsx`：移除顶层 4Hz `positionSeconds` 订阅，仅在切歌/播放态/总时长/Seek 时同步系统 MediaSession，消除全局桥接组件每秒 4 次重渲染与 IPC；
  - `apps/web/src/components/MotionPrimitives.tsx` & `apps/web/src/features/player/PlaylistDrawer.tsx`：`DrawerShell` 支持 `backdropBlur` 开关，`PlaylistDrawer` 在沉浸页上方关闭双层实时高斯模糊，提升 `overscan` 至 `24`、补充稳定 `getItemKey` 并添加 `contain: layout style paint`；
  - `apps/web/src/components/chunkPreloadRecovery.ts`、`AppErrorBoundary.tsx` & `main.tsx`：接入全局错误边界与 `vite:preloadError` 一次性自动刷新恢复（15 秒冷却防死循环），彻底杜绝热部署分包失效白屏；
  - `apps/web/src/features/library/DuplicatesWorkspacePanel.tsx`：重复分组列表改为每页 20 组分页渲染，筛选变更自动重置第 1 页。
- **验证证据**：
  - 新增 4 个单元测试文件：`chunkPreloadRecovery.test.ts`、`AppErrorBoundary.test.tsx`、`audioAnalyser.test.ts`、`AnimatedLyricLine.test.tsx`；
  - `pnpm qa` 全绿（Biome format/check 0 错 0 警、`tsc --noEmit` 通过、根 Vitest 5/5 文件 25/25 通过、Web Vitest 38/38 文件 124/124 通过、Rust Clippy 0 警、Nextest 569/569 通过、`pnpm docs:api:check` 通过）；
  - `pnpm web:build` 生产构建通过，MacBook 浏览器真机实测沉浸页噪点已消除。
- **规范**：无需更新 — 完整沿用现有 React 组件拆分、中文文档注释与 Vitest 测试规范，所有门禁已由 `pnpm qa` 兜底。
