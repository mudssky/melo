# Web 端动效体系修复与全面交互动效优化（方案已确认）

## Goal

引入轻量 `motion`（`motion/react` + `LazyMotion` + `domAnimation`）重构 `apps/web` 的统一动效基础设施，彻底修复既有零依赖原语的首帧跳帧、样式冲突与幽灵类名缺陷，并系统性补齐 Web 端全站缺失的交互动效，打造**克制精致（类 Apple Music / Linear）**、流畅且支持全局动效偏好开关的交互体验。

## Verified Current State & Root Causes

历史提交 `479e37f`（零依赖微动效原语）与 `8b934f8`（沉浸页 60fps 歌词动效引擎）曾做过动效建设，但排查当前源码发现两类叠加问题导致当前体感“几乎没有动效”：

### 1. 既有动效静默失效与退化（已核实）

1. **首次懒加载挂载与单帧 rAF 导致进场动画普遍被跳过**
   - `apps/web/src/components/MotionPrimitives.tsx` 的 `useAnimatedPresence(open, exitMs)` 使用 `useState(open)` 初始化 `visible`。
   - `apps/web/src/App.tsx`（`b2604b7`）对 `ImmersivePlayer`、`CommandPalette`、`TagEditorDrawer`、`SongFootprintDrawer` 引入了 `hasMounted*` + `React.lazy` 延迟挂载；首次打开时首帧即为 `open=true`，无 `closed -> open` 跃迁；二次打开仅靠单帧 `requestAnimationFrame` 也容易被浏览器跳过过渡。
2. **沉浸页根容器过渡属性冲突**
   - `apps/web/src/features/player/ImmersivePlayer.tsx:399` 同时挂了 `.melo-sheet-up` 与 Tailwind `transition-[background] duration-700`，导致进退场位移与切歌背景渐变互相干扰。
3. **音量浮窗引用了未定义的 CSS 类名**
   - `apps/web/src/features/player/VolumePopoverButton.tsx:209` 使用了未在 `tokens.css` 定义的 `melo-popover-pop`，且无进退场挂载控制，导致纯硬弹出/硬消失。
4. **后续新增的高频弹窗与提示完全未接入动效壳**
   - `LibraryMaintenanceModal.tsx`、`PlaylistImportModal.tsx`、`AlbumsAndPlaylistsView.tsx` 中的歌单新建弹窗/上下文菜单、`App.tsx` 的 `Toast`（仅有进场无退场）均缺失统一进退场过渡。
5. **既有切页动效过于微弱**
   - `.melo-view-enter` 仅 `translateY(4px)` + `140ms`，配合 `Suspense` 切换几乎无感知。

### 2. 全站交互动效覆盖面过窄

除沉浸页歌词、黑胶旋转与少量按钮 `:active` 缩放外，主工作台高频交互（导航激活切换、侧栏歌单折叠、Tab 滑块、切歌过渡、播放律动指示、收藏/评分反馈、曲目分组折叠、专辑/歌单详情下钻与卡片交互、浮窗/弹窗等）均为静态硬切。

---

## Confirmed Design Decisions（2026-12-30 定稿）

1. **技术底座：引入 `motion`（`motion/react`）+ `LazyMotion` 按需加载**
   - 在 `apps/web/package.json` 引入 `motion`，根部挂载 `<MotionConfig>` 与 `<LazyMotion features={domAnimation} strict>`，组件内使用 `m.*` 与 `AnimatePresence`，兼顾更细腻的物理阻尼/共享布局动效（`layoutId`）与轻量包体（不引入全量 `domMax` 拖拽物理引擎）。
   - 统一封装 `MotionPrimitives.tsx` 动效原语（统一曲线/时长常量、`DrawerShell`、`ModalShell`、`PopoverShell`、`SegmentedControl` / 滑动指示器、`CollapsibleSection`、`AnimatedSwitch` 等），让各业务模块声明式复用、长期易维护。
2. **动效风格：克制精致型（Apple Music / Linear 风格）**
   - 时长收敛在 `140ms–280ms`（微反馈 `120–160ms`、浮层/切页 `180–240ms`、沉浸页展开/收起 `260–320ms`）；
   - 以柔顺阻尼曲线（`[0.22, 1, 0.36, 1]`）与轻微过冲弹簧（`stiffness: 420–500, damping: 32–36`，无夸张弹跳）为主，不拖泥带水、不干扰高频切歌与曲库操作。
3. **全局动效开关（持久化 + 双轨生效）**
   - 在 `skinStore.ts`（`melo.v2.skin` 持久化结构）中新增 `motionMode: 'system' | 'full' | 'reduced'`（默认 `'system'`，向下兼容旧缓存）：
     - `'system'`：跟随操作系统 `prefers-reduced-motion`（`MotionConfig reducedMotion="user"`）；
     - `'full'`：强制开启完整精致动效（`MotionConfig reducedMotion="never"`，同时通过 `html[data-motion="full"]` 放行 CSS 动效）；
     - `'reduced'`：强制减弱动效（`MotionConfig reducedMotion="always"`，同时通过 `html[data-motion="reduced"]` 禁用 CSS keyframes/transitions 与律动柱）。
   - 在 `SkinCenterPopover`（外观与换肤中心）提供三档切换控件（`跟随系统 / 标准 / 减弱`），并在 `CommandPalette` 补齐快捷切换命令。

---

## Full Coverage Scope（全站补齐清单）

### 1. 动效底座与全部浮层/弹窗/抽屉修复（P0）

- `MotionPrimitives.tsx` & `tokens.css`：
  - 基于 `motion/react`（`m` + `AnimatePresence`）重写 `DrawerShell`、`PopoverShell`，新增 `ModalShell` 与 `CollapsibleSection`；
  - 彻底解决 `React.lazy` 首次挂载 `open=true` 跳帧问题（`AnimatePresence` 配合 `initial` 初始态，无论首次还是重复打开 100% 播完进退场）。
- 全站浮层统一接管：
  - 抽屉：`PlaylistDrawer`、`TagEditorDrawer`、`SongFootprintDrawer`、`PlayerSkinDrawer`；
  - 弹窗：`CommandPalette`、`LibraryMaintenanceModal`、`PlaylistImportModal`、`AlbumsAndPlaylistsView` 新建/编辑歌单弹窗；
  - 浮窗：`SkinCenterPopover`、`AudioStatusPopover`、移动端导航菜单、`VolumePopoverButton`（消除幽灵类名 `melo-popover-pop`，支持锚定向上微缩放进退场）、歌单卡片更多操作菜单；
  - 提示与沉浸页：全局 `Toast`（`AnimatePresence` 进退场 + 新消息轻量刷新）、`ImmersivePlayer`（拆离背景渐变层与进退场过渡层，消除 `transition-[background]` 冲突，实现从底栏平滑上浮展开与柔和收起）、`FloatingLyrics`（Web 悬浮歌词出现/隐藏过渡）。

### 2. 歌曲播放页（`ImmersivePlayer`）专项动效打磨（P1）

- **展开与收起**：拆离背景渐变层与进退场壳层，用 `motion/react` 实现平滑上浮展开与柔和收起，顶部收起栏、视觉舞台、歌词列与底部播控带极轻错峰（30–50ms），彻底修复首次打开跳帧与样式冲突。
- **切歌背景氛围流转（解决 CSS gradient 硬跳）**：CSS 原生无法平滑插值 `radial-gradient` / `linear-gradient`，当前切歌时氛围背景实际上是瞬间硬切；改为双层背景 crossfade，让封面取色背景在切歌与切换浅/深色表面时像 Apple Music 一样柔和溶变。
- **切歌舞台过渡**：切歌时，唱片盘心/方封封面图与右侧歌曲标题、艺人/专辑副标题统一接入柔和 crossfade + 轻位移过渡；经典唱机在切歌/暂停时保持阻尼落针与抬针协调。
- **4 套播放页皮肤切换过渡**：在 `classic-vinyl`（经典唱机）、`cover-glow`（流光方封）、`lyric-cinema`（流动歌词）、`retro-tape`（复古磁带机）之间切换时，左侧视觉舞台与流动歌词背景光斑使用 `AnimatePresence` 平滑交叉淡入缩放，告别生硬闪切。
- **流光方封播放/暂停微状态**：参考 Apple Music 克制风格，播放态方封舒展（`scale: 1`）配饱满柔光阴影，暂停态轻柔微收（`scale: 0.94`）并收敛光影，补齐此前流光方封在播放/暂停时完全静止的状态空白。
- **歌词聚焦与播控细节**：
  - 保留现有 60fps 逐字歌词引擎（`AnimatedLyricLine`）与频谱 Canvas（`AudioSpectrumCanvas`），优化激活歌词行聚焦缩放方式（减少 `font-size` 动画触发的整列重排抖动），并让频谱样式切换/显隐柔和淡入淡出；
  - 播放页底部主播放/暂停键（Play ⇄ Pause 微缩淡切 + 播放态柔和光晕）、循环模式图标切换、红心/半星评分与音量浮窗同步升级微动效。

### 3. 导航、视图与分段切换（P1）

- **主侧栏与主工作台**：
  - 侧栏导航激活项增加共享滑动背景指示器（`layoutId="sidebar-nav-pill"`）；
  - 侧栏收起/展开平滑宽度过渡，文字标签与徽章柔和淡入淡出避免折行闪烁；
  - 侧栏「歌单直达」折叠区使用平滑高度+透明度展开/收起，右侧 `ChevronRight` 旋转 90° 而非硬切图标；
  - 主内容区切页动画升级（清晰的微位移 + 淡入，兼顾 `Suspense` 切换顺滑感）。
- **子视图下钻与分段 Tab 滑块**：
  - `AlbumsView`（专辑墙 4 视图切换器 + 专辑总览 ⇄ 专辑详情切换）、`AlbumsAndPlaylistsView`（歌单总览 ⇄ 歌单详情切换）、`ArtistsView`（艺人卡片 ⇄ 艺人曲目下钻）；
  - `LibraryMaintenanceModal`（目录扫描 / 查重双 Tab）、`PlayerSkinDrawer`（皮肤画廊 / 全局表现双 Tab）、`PlaylistImportModal`（导入模式 Tab）、`TrackTable`（分组模式切换器）、`ListeningStatsView`（时间范围切换）统一接入滑动高亮指示器（`layoutId`）。

### 4. 播放器、曲库与高频微交互（P1）

- **底栏 `PlayerBar`**：
  - 切歌时封面图与歌名/艺人信息平滑 crossfade + 微位移过渡；
  - 播放/暂停按钮微弹性切换反馈，切歌/循环/歌词/队列图标按钮统一按压回弹；
  - `RangeSlider` 悬停/拖拽态微气泡淡入淡出与手柄柔和缩放。
- **曲库与曲目列表（`TrackTable` / `PreferenceControls` / `LibraryView`）**：
  - 当前播放行增加轻量 CSS 音频律动柱（播放时三柱轻盈起伏，暂停时回落静默，减弱动效模式静态显示）；
  - 收藏红心点击弹性微放大、星级评分 hover/点击逐星轻反馈；
  - 曲目分组折叠/展开箭头旋转过渡（`ChevronRight` 旋转）与分组头部视觉反馈；
  - `ScanProgressBanner`、`DuplicatesSummaryCard` 等状态条出现/消失平滑过渡。
- **封面墙与卡片反馈（`AlbumsView` / `AlbumsAndPlaylistsView` / `ArtistsView`）**：
  - 统一专辑/歌单/艺人卡片 hover 轻抬升、边框微亮与悬浮播放键上浮渐显节奏，封面加载渐现（fade-in）保持一致。

### 5. 非目标与性能红线

- 不重写 60fps 逐字歌词引擎（`AnimatedLyricLine`）与频谱 Canvas（`AudioSpectrumCanvas`），仅保障外层切换与全局 `motionMode` 协调。
- 严禁在虚拟滚动行定位容器（`TrackTable`、`AlbumsView`、`AlbumsAndPlaylistsView` 的 `translateY(virtualRow.start)` 节点）叠加 `transition` 或 `layout` 动画，确保千首级大曲库滚动零拖影、零掉帧。
- 不改动后端 Rust API、数据库结构或 OpenAPI 契约。

## Verification

- **单元测试**：
  - 更新 `MotionPrimitives.test.tsx`（覆盖 `DrawerShell` / `ModalShell` / `PopoverShell` 首次 `open=true` 挂载与关闭卸载行为、`CollapsibleSection` 切换）；
  - 更新 `skinStore.test.ts`（覆盖 `motionMode` 默认值、持久化恢复、`data-motion` DOM 属性同步）；
  - 验证 `VolumePopoverButton.test.tsx`、`LibraryMaintenanceModal.test.tsx`、`PlayerSkinDrawer.test.tsx`、`TrackTable.test.tsx`、`PreferenceControls.test.tsx` 等现有交互单测全绿（遵循测试规范，不写纯 CSS 样式断言）。
- **工程门禁**：在 `apps/melo` 运行 `pnpm qa`（format + lint + test + docs:api:check）。
- **真实浏览器视觉验收**：实际启动 Melo Web 端，逐项核验首次打开沉浸页/命令面板/抽屉/曲库维护弹窗/导入歌单弹窗/音量浮窗、侧栏导航与折叠、切歌底栏过渡、播放律动柱、收藏与评分微反馈、大列表虚拟滚动流畅度，以及「跟随系统 / 标准 / 减弱」三档动效切换效果。

## Checklist

- [x] 与用户确认技术路线（引入 `motion` + `LazyMotion`）、动效风格（克制精致型）与全局动效开关方案
- [x] 安装 `motion` 并在 `App.tsx` / `skinStore.ts` / `SkinCenterPopover.tsx` / `CommandPalette.tsx` 接入 `MotionConfig`、`LazyMotion` 与三档 `motionMode` 开关（同步 `html[data-motion]` 与 `tokens.css`）
- [x] 重构 `MotionPrimitives.tsx`（基于 `motion/react` 升级 `DrawerShell`/`PopoverShell`，新增 `ModalShell`/`CollapsibleSection`/滑动指示器原语），彻底修复首帧跳帧与退场问题
- [x] 补齐全站浮层动效：`ImmersivePlayer`（修复样式冲突）、`VolumePopoverButton`（修复幽灵类名）、`LibraryMaintenanceModal`、`PlaylistImportModal`、歌单弹窗/菜单、`Toast`、`FloatingLyrics`
- [x] 补齐歌曲播放页（`ImmersivePlayer`）专项动效：双层背景渐变 crossfade、切歌封面/标题过渡、4 套皮肤切换过渡、流光方封播放/暂停微缩放、歌词聚焦平滑化与播放页播控/频谱微动效
- [x] 补齐导航与视图动效：侧栏激活滑块与折叠过渡、歌单直达展开、主视图切页、专辑/歌单/艺人下钻过渡、全站分段 Tab 滑块
- [x] 补齐播放器与曲库微交互：`PlayerBar` 切歌封面/曲名过渡、播放中律动柱、收藏红心与评分微反馈、曲目分组箭头旋转与封面墙 hover 节奏统一（严守虚拟滚动零拖影）
- [x] 补齐单测并通过 `pnpm qa`，启动真实浏览器完成全场景视觉与减弱动效验收

## Delivery & Verification Evidence

- **实际交付**：
  - 依赖与底座：`apps/web/package.json` 引入 `motion@^15.0.3`，在 `main.tsx` 挂载 `<AppMotionProvider>`（`<MotionConfig>` + `<LazyMotion features={domLayout}>`）；`skinStore.ts` 新增三档持久化 `motionMode: 'system' | 'full' | 'reduced'` 并同步 `html[data-motion]`，在 `SkinCenterPopover` 与 `CommandPalette` 开放切换。
  - 原语与浮层：`MotionPrimitives.tsx` 基于 `motion/react` 重构 `DrawerShell`、`PopoverShell`（支持 4 方向 `origin`），新增 `ModalShell`、`CollapsibleSection`、`MotionTabIndicator`、`PlayingEqualizer`，并彻底移除旧的 `useAnimatedPresence` 与失效类名。统一接管 `CommandPalette`、`LibraryMaintenanceModal`、`PlaylistImportModal`、新建歌单弹窗、歌单卡片快捷菜单、`VolumePopoverButton`、`AudioStatusPopover`、`FloatingLyrics` 与全局 `Toast`。
  - 歌曲播放页（`ImmersivePlayer.tsx`）：分离双层氛围背景渐变 crossfade、加入进退场错峰与 4 套皮肤切换过渡、切歌盘心/方封与歌名副标题过渡、流光方封播放/暂停微呼吸（`1` / `0.94`）、歌词激活行改为合成层 `scale` 聚焦减少重排抖动、频谱显隐平滑过渡以及播放/暂停与循环模式图标微动效。
  - 导航、曲库与微交互：侧栏导航共享 `layoutId="sidebar-nav-pill"` 滑块与歌单直达平滑折叠；全站 7 处分段 Tab 接入滑动指示器；`PlayerBar` 切歌封面与曲名过渡；`TrackTable` 新增当前播放行三柱音频律动柱、分组折叠箭头平滑旋转并修复虚拟滚动行 `transition` 误含 `transform` 隐患（改为 `transition-colors`）；`PreferenceControls` 收藏红心弹跳与半星评分悬停微缩放；专辑墙/歌单墙/艺人墙统一 `.melo-card-lift` 抬升手感与详情下钻过渡。
- **验证证据**：
  - `pnpm qa`（含 Biome 0 error / 0 warning、`tsc --noEmit`、根仓 25 条 TS 测试、`@melo/web` 27 文件 91 条单测、`cargo fmt/clippy` + 535 条 Rust 测试、`docs:api:check`）全绿通过；
  - `pnpm --filter @melo/web build` 生产构建通过（370ms）；
  - 真实 Chromium（`playwright-cli` 驱动 `vite preview`）实测通过：外观中心三档动效开关正确同步 `data-motion`（`reduced` / `full` / `null`）、音量浮窗弹出与 Esc 关闭、首次懒加载打开沉浸播放页 + 播放页换肤抽屉双 Tab + 退场收起、命令面板动效指令展示与侧栏导航切换全部正常，零 `pageErrors`。
- **规范**：已修订 — 已在 `apps/melo/.trellis/spec/frontend/component-guidelines.md` 补充 Web 动效原语复用（`AppMotionProvider` / `MotionPrimitives.tsx` / `m.*`）与虚拟滚动行 `translateY` 禁用通用 `transition`/`layout` 两条约定。
