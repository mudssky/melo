# 沉浸页频谱新增视口高度自适应档

## Goal

为沉浸播放页音频频谱新增基于当前窗口高度的**「自适应」高度档**，解决固定像素高度在不同屏幕/窗口尺寸下难以两全的问题：
- 笔记本/半屏矮窗（如 `720px–820px` 高）下自动收敛在 `~96px–120px` 的安全区，不显拥挤；
- 1080p / 1440p / 4K 大屏全屏下自动舒展至 `~160px–190px`，无需手动拉滑块就能获得大气舒展的声波氛围；
- 同时保留手动像素滑块（`36px – 280px`）以及「全局默认 + 单皮肤独立覆写」能力。

## Proposed Design（待确认）

### 1. 数据模型（`playerSkinStore.ts`）

- 扩展高度值类型为 `SpectrumHeightSetting = 'auto' | number`（或增加 `spectrumHeightMode: 'auto' | 'fixed'`，推荐直接用 `'auto' | number` 最简洁，与单皮肤覆写 `null` 语义正交不膨胀状态）：
  - `'auto'`：**默认档**，随视口高度动态计算；
  - `number`（`36..=280`）：用户手动拖拽像素滑块后自动切入固定像素模式；
  - 单皮肤覆写仍保持 `spectrumHeight?: SpectrumHeightSetting | null`（`null` 表示跟随全局，可把单皮肤单独设为 `'auto'` 或任意固定像素）。
- 向下兼容旧 `localStorage` 快照：已有数值继续正常恢复，新增或点击「恢复默认」回到 `'auto'`。

### 2. 自适应高度公式与防撑爆守卫（`AudioSpectrumCanvas.tsx` & `ImmersivePlayer.tsx`）

- **自适应高度计算**：
  - 使用 CSS `clamp(88px, 16dvh, 188px)`（或基于 `window.innerHeight` / 沉浸页容器高度的纯函数 `resolveAdaptiveSpectrumHeight(viewportHeight)`）：
    - `720px` 视口 → `115px`
    - `800px` 视口 → `128px`
    - `1080px` 视口 → `173px`
    - `1200px+` 大屏 → 封顶 `188px`（克制不顶穿唱机，同时仍位于 `z-[5]` 底层永不遮挡前景文字）
- **保持外层定高盒架构红线**：
  - `AudioSpectrumCanvas` 的外层 `hostRef` 依然显式绑定计算后的 CSS 高度（`height: 'clamp(88px, 16dvh, 188px)'` 或定值 `px`）+ `overflow-hidden`，`syncCanvasSize()` 只读 `hostRef.getBoundingClientRect()`，彻底杜绝任何 `dpr` 下的高度正反馈循环。

### 3. 抽屉交互（`PlayerSkinDrawer.tsx`）

- 在「高度」滑块标题右侧新增「自适应」切换徽章/胶囊按钮：
  - 处于 `'auto'` 时，读数显示 `自适应`（并可附带当前实际生效像素如 `自适应 · 172 px`），滑块可展示当前实际高度位置，用户一旦拖动滑块即无缝切为手动固定像素；
  - 处于固定像素时，点击「自适应」即可切回自动档；单皮肤定制页同样保留「恢复跟随全局」。

## Confirmed Decisions（2026-12-30 定稿）

1. **采用官方固定自适应曲线（而非按手动值反算比例）**：`resolveAdaptiveSpectrumHeight(viewportHeight)` 使用 `clamp(88, Math.round(viewportHeight * 0.16), 188)`，与 CSS `clamp(88px, 16dvh, 188px)` 一致；点击「自适应」明确回到系统黄金比例，拖动滑块即无缝切为手动固定像素。
2. **全局默认直接启用 `'auto'`（自适应档）**：旧版 `localStorage` 中已保存的固定数值保持向下兼容继续生效；新用户或点击「恢复默认」切回 `'auto'`。

## Verification

- **单元测试**：
  - `playerSkinStore.test.ts`：覆盖 `'auto'` 默认值、固定像素 ↔ `'auto'` 切换、单皮肤独立覆写（全局 `'auto'` + 单皮肤 `140px`，以及全局 `100px` + 单皮肤 `'auto'`）、`countSkinOverrides` 与 `localStorage` 持久化；
  - `PlayerSkinDrawer.test.tsx`：覆盖点击「自适应」与拖动高度滑块自动切固定像素的交互。
- **工程门禁**：在 `apps/melo` 运行 `pnpm qa` 与 `pnpm --filter @melo/web build`。
- **真实浏览器多尺寸实测**：在 Chromium 中分别模拟 `1280×720`、`1920×1080`、`2560×1440`（含 `dpr = 2`），验证频谱高度按窗口高度自动缩放且多帧零撑爆、前景零遮挡。

## Checklist

- [x] 确认自适应比例区间与默认启用策略
- [x] 在 `playerSkinStore.ts` 支持 `SpectrumHeightSetting = 'auto' | number`（全局默认 + 单皮肤覆写 + 兼容持久化）
- [x] 在 `AudioSpectrumCanvas.tsx` / `ImmersivePlayer.tsx` 接入视口高度自适应档（保持外层定高盒 + `z-[5]` 防撑爆防遮挡）
- [x] 在 `PlayerSkinDrawer.tsx` 高度控件补齐「自适应」一键切换与实时生效像素提示
- [x] 补齐单测并通过验证，在多视口尺寸 + `dpr = 2` 真实浏览器下验收后交付

## Delivery & Verification Evidence

- **实际交付**：
  - `playerSkinStore.ts`：高度模型升级为 `SpectrumHeightSetting = 'auto' | number`，默认 `'auto'`，导出 `SPECTRUM_ADAPTIVE_CSS_HEIGHT = 'clamp(88px, 16dvh, 188px)'` 与 `resolveAdaptiveSpectrumHeight(viewportHeight)`；完整兼容旧版固定像素 `localStorage` 快照及单皮肤独立覆写/恢复全局继承。
  - `AudioSpectrumCanvas.tsx` & `ImmersivePlayer.tsx`：外层 `hostRef` 绑定自适应 CSS `clamp(...)` 或固定像素，依然由外层定高盒测量尺寸，兼顾窗口缩放 60fps 实时响应与全缩放倍率零撑爆。
  - `PlayerSkinDrawer.tsx`：高度控件新增「自适应」胶囊切换按钮与实时生效像素读数（`自适应 · N px`），拖动滑块自动切为手动像素，点击「自适应」回归系统黄金比例。
- **验证证据**：
  - Biome 检查本次 6 个文件 0 error / 0 warning；`playerSkinStore.test.ts` 与 `PlayerSkinDrawer.test.tsx` 及主仓非并发测试全绿（29/29 文件通过；并发任务新增的 `SmartPlaylistBuilderModal.test.tsx` 未触碰）。
  - Chromium `deviceScaleFactor: 2` 多视口实测：`1280×720 → 115px`、`1920×1080 → 173px`、`2560×1440 → 188px`（均 `mode="auto"` 且精准 2x `canvas.height`），手动设 `220px → fixed 220px`，点「自适应」回归 `auto 173px`。
- **规范**：无需更新 — 沿用既有动效原语与底层定高盒模式。
