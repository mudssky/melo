# 刮削弹窗封面歌词预览与播放页无损实景预览

## Goal

为单曲刮削弹窗增加封面高清灯箱对比、可读歌词解析与点击对轴、以及复用沉浸播放页的无损实景预览模式（自动单曲循环、原/新一键切换、候选取步、直接保存与退出恢复原现场），同时修复 YRC/QRC 混排 LRC 译文行的解析丢失问题。

## Scope

1. **弹窗内增强预览**（`apps/web/src/features/library/ScrapePreviewWidgets.tsx`、`apps/web/src/features/library/TrackScrapeModal.tsx`）：
   - 封面高清灯箱对比（`CoverLightboxModal`）：支持并排对比 / 原图 / 新图切换与尺寸元信息展示。
   - 可读歌词预览（`ReadableLyricsPreview`）：支持「可读排版 / 原始文本 / 新旧对比」三种视图，展示逐字/逐行/纯文本标记与双语译文；当当前正在播放同一首曲目时，支持实时跟随高亮与点击某行跳转对轴。
2. **沉浸播放页无损实景预览**（`apps/web/src/features/player/scrapePreviewStore.ts`、`apps/web/src/features/player/playerStore.ts`、`apps/web/src/features/player/AudioPlaybackBridge.tsx`、`apps/web/src/features/player/ImmersivePlayer.tsx`、`apps/web/src/features/player/coverPalette.ts`、`apps/web/src/App.tsx`）：
   - 复用既有 `ImmersivePlayer` 进入预览态：自动切到目标曲目并开启单曲循环试听，期间禁止写入 `localStorage` 播放会话且屏蔽听歌统计上报。
   - 顶部语义化预览控制条（`<section>`）：支持「原信息 / 预览新信息」一键切换、上一条/下一条候选切换、「返回刮削弹窗」「直接保存」「退出预览」。
   - `displayTrack` 覆盖标题、艺人、专辑、封面（含 `data:` URL 动态配色兼容）与解析后的歌词舞台；退出预览时无损恢复进入前的播放列表、曲目、进度、循环模式与播停状态；`Esc` 优先从预览页退回刮削弹窗。
3. **混排双语歌词解析修复**（`apps/web/src/lib/lyrics.ts`、`apps/web/src/lib/lyrics.test.ts`）：
   - 修复 YRC/QRC 逐字歌词尾部附带 `[mm:ss.xx]` LRC 译文行时被解析器丢弃的缺陷，新增 `extractAppendedLrcLines` 与逐字优先的双语合并策略。

## Acceptance Criteria

- [x] 单曲刮削弹窗支持点击封面打开高清灯箱对比（并排 / 原图 / 新图）。
- [x] 单曲刮削弹窗支持歌词「可读 / 源码 / 对比」视图、译文展示与同曲播放对轴跳转。
- [x] 点击「播放页实景预览」可复用 `ImmersivePlayer` 预览标题/艺人/专辑/封面/歌词及动态配色，自动单曲循环且不污染持久化会话与听歌统计。
- [x] 实景预览支持原/新一键切换、候选上下切换、直接落盘保存、`Esc` 返回弹窗与退出无损恢复原播放现场。
- [x] YRC/QRC 混排 LRC 译文行解析缺陷已修复并补充单测。
- [x] `pnpm qa:ts` 全量检查通过，且已完成本地外部 Web 构建与热部署验证。

## Verification Evidence

- `pnpm qa:ts`：Biome format（200 files）、Biome lint（203 files）、`tsc --noEmit`（root + `@melo/web`）、Root Vitest（7 files / 30 tests）、Web Vitest（41 files / 142 tests，含 `TrackScrapeModal.test.tsx` 与 `lyrics.test.ts` 新增用例）全部通过。
- `pnpm deploy:web --verify-url http://127.0.0.1:38070`：构建耗时 1.43s，已原子同步至外部静态目录，实测 `x-melo-web-source=external`，生效 bundle `index-B4w9KMVu.js`。
