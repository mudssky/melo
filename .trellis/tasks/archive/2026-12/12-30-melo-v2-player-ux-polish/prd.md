# 播放器页面交互与刮削闭环体验优化

## Goal

优化 Melo v2 沉浸播放页、歌词舞台、底部播控栏与播放列表抽屉的 4 项高频听歌交互，打通听歌与在线刮削闭环，并修复覆盖层 `Esc` 穿透与新封面即时刷新缺陷，同时保持既有 60fps 合成层与轻量化存储性能约束（零全屏 `backdrop-blur`、非激活行零多余重渲染）。

## Scope & Requirements

### 1. 播放页直达「在线刮削」与封面即时刷新

- **无歌词空状态可操作化**：[ImmersiveLyricsStage.tsx](apps/web/src/features/player/ImmersiveLyricsStage.tsx) 无歌词时提供可点击的主按钮「在线匹配歌词与封面」与次按钮「编辑歌曲信息」。
- **沉浸页底部直达刮削**：[ImmersiveTransportBar.tsx](apps/web/src/features/player/ImmersiveTransportBar.tsx) 曲目操作区新增轻量的「在线刮削」入口，同时在窄屏（`< md`）补充快捷入口，点击直达单曲刮削弹窗（无需先打开标签抽屉再二次点击）。
- **独立直达刮削封装**：[App.tsx](apps/web/src/App.tsx) 挂载懒加载直达刮削能力（复用 [TrackScrapeModal.tsx](apps/web/src/features/library/TrackScrapeModal.tsx)，独立打开时隐藏仅用于表单回填的「填入编辑表单」按钮，保留「直接安全保存」并支持按需跳转完整编辑抽屉）。
- **封面即时刷新**：在 [media.ts](apps/web/src/api/media.ts) 暴露封面版本号订阅（`useSongArtworkRevision` / `subscribeSongArtworkRevision`），使 [ImmersivePlayer.tsx](apps/web/src/features/player/ImmersivePlayer.tsx) 与 [PlayerBar.tsx](apps/web/src/features/player/PlayerBar.tsx) 在封面版本递增时自动清除 `imgFailedId`、刷新 `<img>` 并重新提取动态配色。

### 2. 歌词手翻暂停自动跟随 + 居中跳转提示 + 译文与时间微调

- **手翻不抢滚**：[ImmersivePlayer.tsx](apps/web/src/features/player/ImmersivePlayer.tsx) / [ImmersiveLyricsStage.tsx](apps/web/src/features/player/ImmersiveLyricsStage.tsx) 侦测用户主动滚轮或触摸滚动后，暂停自动 `scrollIntoView`（约 3.5 秒无操作自动恢复），期间在歌词区底部展示轻巧胶囊按钮「回到当前歌词」，点击立即复位。
- **居中对齐可点击提示**：居中对齐模式下悬停歌词行同样给出时间戳跳转提示（不挤压居中视觉重心）。
- **轻量歌词工具条（hover/focus 显现，不破坏极简氛围）**：
  - 有译文行时支持一键切换「显示/隐藏译文」（`localStorage` 持久化）；
  - 支持当前会话歌词时间偏移微调（`-0.5s` / `归零` / `+0.5s`，同步作用到激活行定位、逐字扫色与点击跳转，切歌自动归零）；
  - 快捷「换歌词」按钮直达在线刮削弹窗。

### 3. 播放器快捷键扩展与 `Esc` 分层关闭修复

- **全局媒体快捷键**（[App.tsx](apps/web/src/App.tsx) 非输入控件焦点时生效）：
  - `ArrowLeft` / `ArrowRight`：快退 / 快进 5 秒；
  - `Shift + ArrowLeft` / `Shift + ArrowRight`：上一首 / 下一首；
  - `ArrowUp` / `ArrowDown`：音量 +5% / -5%；
  - `M`：静音切换。
- **`Esc` 顶层唯一消费栈**（[MotionPrimitives.tsx](apps/web/src/components/MotionPrimitives.tsx) + [PlayerSkinDrawer.tsx](apps/web/src/features/player/PlayerSkinDrawer.tsx) + [App.tsx](apps/web/src/App.tsx)）：
  - 在 `MotionPrimitives.tsx` 实现基于模块栈的 `useEscapeDismiss(open, onClose)`，统一由 `ModalShell` 与 `DrawerShell`（默认开启 `closeOnEsc = true`）注册；
  - `Escape` 事件采用 capture 阶段仅关闭栈顶浮层并 `stopImmediatePropagation()`，彻底修复打开「播放页外观抽屉」或弹窗后按 `Esc` 误把整个沉浸播放页一并收起的穿透问题。

### 4. 播放列表抽屉防误触与队列检索定位

- **清空防误触**：[PlaylistDrawer.tsx](apps/web/src/features/player/PlaylistDrawer.tsx) 顶部「清空」按钮点击首次进入 3 秒「确认清空」态，二次点击才真正清空。
- **队列内快速筛选与定位**：
  - 队列 ≥ 8 首时展示紧凑搜索框（按歌名/艺人实时过滤，保留原始索引点击播放与移出）；
  - 提供「定位当前播放」小按钮，一键滚动回当前曲目。

## Acceptance Criteria

- [x] AC1: 沉浸播放页无歌词空状态及底部播控区可一键打开在线刮削弹窗并直接保存；保存新封面后 `ImmersivePlayer` 封面、动态色板与 `PlayerBar` 缩略图无需切歌即自动刷新。
- [x] AC2: 歌词区手动滚动暂停自动回拉并显示「回到当前歌词」胶囊；居中对齐悬停有跳转提示；支持译文显隐切换、±0.5s 歌词时间微调与快捷「换歌词」入口。
- [x] AC3: `←/→`、`Shift+←/→`、`↑/↓`、`M` 快捷键在非输入焦点下正常工作；打开 `PlayerSkinDrawer` 或 `ModalShell` 时按 `Esc` 仅关闭最顶层弹层，不穿透关闭沉浸播放页。
- [x] AC4: `PlaylistDrawer` 清空队列需二次确认（防误触），支持按关键词筛选队列与一键定位当前曲目。
- [x] AC5: 补充覆盖上述交互的 Vitest 单测，`pnpm qa:ts` 全绿，并通过构建/热部署到本机 `melo.service` 验证。

## Verification Evidence

- **全量 TypeScript 门禁（`pnpm qa:ts`）**：
  - `biome format .`：198 files checked，无格式问题。
  - `biome check --formatter-enabled=false .`：201 files checked，0 warnings / 0 errors。
  - `tsc --noEmit`（根包 + `@melo/web`）：通过。
  - `vitest run`（根包）：7 test files / 30 tests passed。
  - `pnpm --filter @melo/web test`：41 test files / 139 tests passed（含新增 `PlayerUxPolish.test.tsx` 4 项用例与 `MotionPrimitives.test.tsx` 分层 `Esc` 栈用例）。
- **本机热部署与在线校验（`pnpm deploy:web --verify-url http://172.22.0.1:38070`）**：
  - Vite 生产构建 1.16s 完成并原子同步至 `/mnt/data/native_data/melo/web-dist`。
  - 实时校验 `http://172.22.0.1:38070`：`x-melo-web-source=external`，`bundle=index-DuU4UuBi.js`。
