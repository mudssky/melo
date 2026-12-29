# 歌词动效优化：逐字卡拉 OK 扫色、轻盈渐变与多动效引擎（已完成）

## Confirmed Decisions (2026-12-29)

1. **折中轻量技术路线（已落地）**：
   - 经实测 `@applemusic-like-lyrics/core` + `react` 体积达 2.22 MB 且强绑 7 个 PixiJS v7 peerDeps，而纯解析子包 `@applemusic-like-lyrics/lyric` 仅 434 KB、零 PixiJS/DOM 依赖；
   - 最终采用 **`@applemusic-like-lyrics/lyric` 全格式逐字解析（TTML / YRC / QRC / Enhanced LRC / SPL / 普通 LRC）+ 轻量自研 60fps 逐字动效渲染器**，体积极轻、100% 吃满 Melo 封面动态主色令牌，且复用到悬浮歌词条与 Document PiP 独立窗。
2. **老歌普通 LRC 平滑估算 + 同时间戳双语合并**：
   - 无逐字时间戳的普通 LRC 按词元阅读权重平滑估算逐字覆盖区间，并钳制最大单行演唱时长避免漫长间奏拖慢扫字速度；
   - 自动将共享时间戳的翻译副行合并展示在主歌词下方。
3. **4 档真歌词动效（60fps rAF 实时驱动，暂停/关闭零 CPU）**：
   - **轻盈渐变（`glow`，默认）**：逐字柔边羽化扫色渐变 + 轻微浮起与辉光；
   - **逐字微弹（`bounce`）**：逐字扫色 + 唱到即灵动轻弹上浮回落；
   - **柔光渐显（`fade`）**：整行柔和跨色渐变过渡 + 辉光聚焦；
   - **简约（`simple`）**：利落纯色切换。

## Checklist

- [x] 核实 AMLL 包体积与依赖边界，确认走「`@applemusic-like-lyrics/lyric` 解析 + 轻量自研 60fps 逐字动效渲染器」折中方案
- [x] 接入 `@applemusic-like-lyrics/lyric` 升级 `apps/web/src/lib/lyrics.ts`，支持逐字格式解析、双语副行合并与普通 LRC 语速估算（含完整单元测试）
- [x] 在 `audioAnalyser.ts` 与 `AudioPlaybackBridge.tsx` 补齐 60fps 毫秒级实时播放时间读取桥（暂停/关闭自动停帧零 CPU）
- [x] 实现共享 `AnimatedLyricLine.tsx`（轻盈渐变 / 逐字微弹 / 柔光渐显 / 简约 4 档动效）并同步接入 `ImmersivePlayer`、`PlayerSkinDrawer` 与 `FloatingLyricsSurface`
- [x] 跑通 `pnpm web:build && pnpm qa` 并热更新 `ser8` 验证
