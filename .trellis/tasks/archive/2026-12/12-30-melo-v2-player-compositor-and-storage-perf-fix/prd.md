# 播放页合成层 60fps 重排、572KB 写盘与播放列表滚动 GPU 尖峰修复

## Baseline vs After（MacBook Chrome 159 / Retina 2× / 3370 首播放列表 CDP 实测）

| 指标（2 秒采样） | 修复前（`index-DE3l_64x.js`） | 修复后（`index-Gf-ERijQ.js`） |
|---|---|---|
| 播放列表滚动帧率 | `33.4 fps` | **`60.2 fps`** |
| 滚动单帧最大耗时 (`maxMs`) | **`417.6 ms`** | **`17.7 ms`**（降 95.8%） |
| 滚动掉帧数（`>25ms`） | `17 帧` | **`0 帧`** |
| `DawnPlatformImpl::RunWorkerTask` | **`1102.4 ms (max 406.3ms)`** | **`0 ms`**（彻底消失） |
| 滚动 `GPUTask` 总计 / 峰值 | `985.7 ms / max 431.9 ms` | **`183.5 ms / max 3.5 ms`** |
| 滚动 `RasterTask` 总计 / 峰值 | `341.1 ms / max 31.2 ms` | **`59.1 ms / max 1.8 ms`** |
| 滚动期间后台动画 (`runningAnims`) | 5 个 | **`0 个`** |
| `localStorage` 周期写盘体积 / 耗时 | **`572,014 B / 2.3–3.3 ms`** | **`148 B / 0.0–0.1 ms`**（降 3865×） |
| 静默播放 `LayoutCount` / `RunTask` | `152 次 / 1130 ms` | **`36 次 / 641 ms`** |

## Goal

1. 消除沉浸播放页静默播放态 60fps 主线程 `Layerize + Paint`（移除 SVG `<g>` 的 `melo-tonearm-sway` 连续动画与 `drop-shadow` 滤镜、移除全屏遮挡下的 `z-[49] backdrop-blur-[2px]`、沉浸页打开时暂停底层 `TrackTable` 的 `melo-eq-bar` 动画并停止隐藏 `PlayerBar` 的 4Hz 进度重渲染）。
2. 拆分 `playerStore.ts` 持久化策略：将 572 KB 歌单快照与 ~148 B 轻量化播放状态（`melo.v2.playerState`）解耦，播放进度/音量/模式/切歌/展开态变更不再重序列化 3370 首曲目数组。
3. 优化 `PlaylistDrawer.tsx` 虚拟滚动合成与抽屉叠加表现：抽屉打开时暂停背后黑胶/磁带/极光持续动画，移除虚拟行级 `paint` containment 频繁拆建与冗余过渡，改为外层视口单一 `contain: 'strict'` + 适度 `overscan: 6`，彻底消除 Metal/Dawn 滚动尖峰与闪白。

## Acceptance Criteria

- [x] `ImmersiveArtworkStage.tsx` 移除 SVG `<g>` 连续微晃动画与 `filter: drop-shadow`，支持 `animationsPaused` 在抽屉覆盖时暂停黑胶/磁带旋转。
- [x] `ImmersivePlayer.tsx` 移除 `z-[49]` 遮罩的 `backdrop-blur-[2px]`，并将 `playlistDrawerOpen || skinDrawerOpen` 传入左栏与极光层暂停背景动画。
- [x] `TrackTable.tsx` 在 `immersiveOpen` 为真时暂停不可见的 `PlayingEqualizer`；`PlayerBar.tsx` 在 `immersiveOpen` 为真时冻结隐藏进度订阅，避免 4Hz 双份 `<RangeSlider>` DOM 变异。
- [x] `playerStore.ts` 拆分 `melo.v2.playerSession`（仅曲目列表变更时写）与 `melo.v2.playerState`（进度/音量/模式/索引等标量状态，实测 148 B），刷新恢复与既有测试 100% 兼容并补齐新单测。
- [x] `PlaylistDrawer.tsx` 优化虚拟行结构与 `contain: 'strict'` / `overscan: 6`。
- [x] 通过 `pnpm qa:ts`（47 测试文件 / 165 测试全绿，含 `tests/dev-cli/web-compositor-guard.test.ts` 主 SPA 禁 `backdrop-blur` 静态守卫）、`pnpm deploy:web` 1.80s 热推上线，并连 MacBook CDP 复测确认：
  - 3370 首播放列表高速滚动：`60.2 fps / maxMs 17.7ms / 0 掉帧 / Dawn 0ms`；
  - 换肤抽屉鼠标划动 + 滚动：`blurCount 6 → 0 / Dawn 413ms (max 244.9ms) → 0ms / GPUTask 峰值 249.8ms → 3.8ms`。
- [x] 全局清扫剩余同类隐患：`DrawerShell` / `ModalShell` / `SkinGalleryTab` / `TrackTable` 表头 / `PlaylistWallItems` / `VolumePopoverButton` / `FloatingLyricsSurface` 全去 `backdrop-blur`；极光 `blur-3xl` 改径向渐变；逐字 `drop-shadow` 改 `textShadow`；移除死 `.melo-tonearm-sway` CSS；`ImmersivePlayer` / `FloatingLyrics` / `DesktopRuntimeBridge` 收紧隐藏态 4Hz `positionSeconds` 订阅。
- [x] 用户真机听感确认噪点消失，改动已提交至 `master`。
