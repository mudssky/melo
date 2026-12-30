# 修复沉浸页频谱高度撑爆遮挡并新增频谱幅度/高度/透明度调参（方案已确认）

## Goal

根治 Retina 屏下沉浸页 `AudioSpectrumCanvas` 高度正反馈撑爆、向上冲穿并遮挡唱机/红心/歌词的视觉故障；同时在播放页外观设置中提供**频谱高度、幅度灵敏度与透明度**三项调参（支持**全局默认 + 单皮肤独立覆写**，且允许拉高作为柔和底层氛围背景），默认保持克制不干扰界面与歌词阅读。

## Verified Root Cause（源码已实锤）

当前频谱一路暴涨挡住歌词与红心控件，核心是一起 **CSS 高度回退 × Retina DPR 写回导致的 Canvas 尺寸正反馈雪球效应**，叠加缺乏底层层级隔离与调参控制：

1. **高度正反馈循环（主因）**
   - `apps/web/src/features/player/ImmersivePlayer.tsx:1049-1067` 用 `<m.div className="w-full">` 包裹 `<AudioSpectrumCanvas className="h-[54px]" />`，外层 `m.div` 未设置显式高度（为 `height: auto`）；
   - `apps/web/src/features/player/AudioSpectrumCanvas.tsx:130-133` 的 `<canvas>` 类名为 `pointer-events-none block h-full w-full ${className}`，在 Tailwind CSS 产物顺序中 `h-full` 覆盖了 `h-[54px]`；
   - 当 `<canvas>` 为 `height: 100%` 而父元素 `m.div` 为 `height: auto` 时，浏览器将其布局高度回退为 `<canvas>` 固有像素属性 `canvas.height`（HTML 标准初始值 `150px`，即使在 100% 缩放 `dpr = 1` 下也已达到设计槽高 `54px` 的近 3 倍）；
   - 一旦系统或浏览器存在任何缩放（如 Windows/Linux 125%/150% 缩放或 Retina 屏，`dpr > 1`），`syncCanvasSize()`（`AudioSpectrumCanvas.tsx:65-76`）每帧执行 `canvas.height = Math.round(rect.height * dpr)`，导致下一帧 `rect.height` 持续按 `dpr` 倍数增长（如 `150 -> 188 -> 235 -> 368 -> ...`），外层 `flex items-end` 又缺少 `overflow-hidden`，频谱便一路向上生长，冲穿主舞台、红心评分与歌词列。
2. **层级与边界防护缺失**
   - 频谱容器与主舞台同处 `z-10`（且 DOM 顺序在主舞台之后），一旦溢出就会直接盖在唱机与歌词上方；
   - 缺少显式定高盒 + `overflow-hidden` + 底层氛围层（`z-[5]`，主舞台与底栏为 `z-10`）。
3. **缺少频谱表现力调参**
   - `playerSkinStore.ts` 目前仅支持切换 `spectrumStyle`（5 种样式），不支持调节频谱高度、跳动幅度（灵敏度）与透明度。

---

## Confirmed Design Decisions（2026-12-30 定稿）

1. **彻底修复高度正反馈与防遮挡硬边界（P0）**
   - **独立底层氛围槽（零遮挡架构）**：
     - 将沉浸页频谱容器改为 `pointer-events-none absolute inset-x-0 bottom-[96px] z-[5]`（或位于控制栏上方、主舞台 `z-10` 之下）的独立定高裁剪容器（`height: ${effectiveSpectrumHeight}px` + `overflow-hidden`），同时主舞台与底栏保持 `z-10`；
     - 无论用户将频谱高度调到默认 `44px` 还是拉高到 `160px` 当氛围背景，频谱都严格渲染在唱机、红心评分与歌词**背后**，绝不遮挡文字与可交互控件，也不会顶乱网格布局！
   - **根治 Retina DPR 正反馈**：
     - `AudioSpectrumCanvas.tsx` 用独立定高包装 `div`（`ref={hostRef}`）包裹 `<canvas style={{ width: '100%', height: '100%', display: 'block' }} />`，`syncCanvasSize()` 改为测量 `hostRef.current.getBoundingClientRect()`（容器尺寸，永不受 `canvas.height` 像素属性影响），彻底杜绝 DPR 倍增雪球。
2. **调参作用域：全局默认 + 单皮肤按需独立覆写（与现有 `lyricsMotion` / `lyricsBlur` / `spectrumStyle` 完全一致）**
   - `playerSkinStore.ts` 新增 3 组全局字段与 `PerSkinAppearance` 可选覆写字段（`null` 表示继承全局默认），并纳入 `countSkinOverrides` 统计、单皮肤一键重置与 `localStorage` 向下兼容持久化：
     - **频谱高度（`spectrumHeight`）**：`28px – 160px`（步进 `4px`），**默认 `44px`**（安安静静待在底栏上方安全区；喜欢大氛围背景的用户可拉高到 `120–160px`，且始终在歌词与唱机底层 `z-[5]`）；
     - **跳动幅度 / 灵敏度（`spectrumIntensity`）**：`30% – 140%`（存 `0.3 – 1.4`，步进 `0.05`），**默认 `0.75`（75%）**（克制柔和、波峰不顶格刺眼，调高可释放更强动态张力）；
     - **视觉透明度（`spectrumOpacity`）**：`20% – 100%`（存 `0.2 – 1.0`，步进 `0.05`），**默认 `0.65`（65%）**（温润融底不抢视线）。
   - `PlayerSkinDrawer.tsx`：
     - 「全局表现」Tab：当全局频谱不为 `none` 时，在频谱样式下方展示「高度 / 幅度 / 透明度」三个 `RangeSlider` 与一键恢复默认按钮；
     - 「单皮肤定制」二级页：在频谱分区下同样支持按需覆写这 3 项（展示「跟随全局」/「已覆写」标签与单项恢复继承按钮）。

## Verification

- **单元测试**：
  - `playerSkinStore.test.ts`：覆盖 `spectrumHeight` / `spectrumIntensity` / `spectrumOpacity` 默认值、边界钳位（28..160 / 0.3..1.4 / 0.2..1.0）、单皮肤覆写继承与重置、`countSkinOverrides` 计数及 `localStorage` 持久化恢复；
  - `PlayerSkinDrawer.test.tsx`：覆盖全局与单皮肤定制面板中频谱 3 项滑块的展示/隐藏、调节同步与恢复全局继承。
- **工程门禁**：在 `apps/melo` 运行 `pnpm qa`（format + lint + test + docs:api:check）与 `pnpm --filter @melo/web build`。
- **真实浏览器（Retina `deviceScaleFactor: 2`）实测**：
  - 在 `deviceScaleFactor: 2` 的 Chromium 中打开沉浸播放页连续运行多帧，验证频谱容器与 `<canvas>` 的 `getBoundingClientRect().height` 严格恒等于设定高度（默认 `44px`），绝不随帧数增长；
  - 将高度拉高到 `160px`，确认频谱位于 `z-[5]` 底层氛围区，唱机、红心评分与歌词清晰位于前景 `z-10` 零遮挡、可正常点击。

## Checklist

- [x] 确认调参作用域（全局默认 + 单皮肤独立覆写）与最高高度上限（`28px–160px`，底层 `z-[5]` 永不遮字）
- [x] 修复 `AudioSpectrumCanvas`（测量外层定高容器彻底杜绝 DPR 正反馈）与 `ImmersivePlayer` 频谱独立底层定高槽（`z-[5]` + `overflow-hidden`）
- [x] 在 `playerSkinStore.ts` 新增 `spectrumHeight` / `spectrumIntensity` / `spectrumOpacity` 全局默认、单皮肤覆写、钳位与持久化
- [x] 将 `intensity` / `opacity` 接入 `AudioSpectrumCanvas` 四款频谱绘制链路，并在 `PlayerSkinDrawer.tsx` 全局表现与单皮肤定制页补齐滑块与恢复默认入口
- [x] 补齐单测并通过验证，在 `dpr=2` 真实浏览器下核验多帧无撑爆与零遮挡后交付

## Delivery & Verification Evidence

- **实际交付**：
  - `AudioSpectrumCanvas.tsx`：改为外层定高包装盒 `hostRef` 测量尺寸（彻底阻断 `canvas.height` 在 `dpr > 1` 下反推布局高度的正反馈撑爆，并消除 `dpr = 1` 回退 150px 问题），新增 `heightPx`、`intensity`、`opacity` 三个参数并接入全部 4 款频谱绘制链路。
  - `ImmersivePlayer.tsx`：将频谱移至底栏控制区上方独立的底层氛围槽（`bottom-[96px] z-[5] overflow-hidden`），保留 44px 默认留白占位，主舞台唱机/红心/歌词稳居 `z-10` 前景，即使拉高至 `160px` 也永不遮挡文字与控件。
  - `playerSkinStore.ts` & `PlayerSkinDrawer.tsx`：新增 `spectrumHeight`（`28–160px`，默认 `44px`）、`spectrumIntensity`（`30%–140%`，默认 `75%`）、`spectrumOpacity`（`20%–100%`，默认 `65%`）全局默认与单皮肤独立覆写（`null` 继承全局、纳入 `countSkinOverrides` 计数与重置），在「全局表现」和「单皮肤定制」双入口提供滑块与恢复默认按钮。
- **验证证据**：
  - Biome 检查本次 6 个改动文件 0 error / 0 warning；`@melo/web` 全部 28 个测试文件 95 条单测全绿（含新增 `playerSkinStore.test.ts` 与 `PlayerSkinDrawer.test.tsx` 频谱调参用例）；
  - Chromium `deviceScaleFactor: 2` 实测连续 40+ 帧：默认 `hostH=44 / canvasCssH=44 / canvasAttrH=88 / opacity=0.65 / wrapperZ=5 / stageZ=10`；拉高至 `160px` 为 `hostH=160 / canvasCssH=160 / canvasAttrH=320 / wrapperZ=5 / stageZ=10`；恢复默认回落 `44px / 0.65`。
  - 注：当前工作树存在并发兄弟任务正在修改 `OrganizePathsPanel.tsx` 与部分 Rust 文件，本次仅精确提交本任务 6 个文件，不干扰兄弟任务。
- **规范**：无需更新 — Canvas 测量外层容器属具体实现防错，核心动效与分层规范已在上轮写入 `component-guidelines.md`。
