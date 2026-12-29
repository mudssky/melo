# 歌词动效优化：逐字卡拉 OK 扫色、轻盈渐变与多动效引擎（规划讨论）

## 背景与痛点

当前沉浸播放页歌词仍停留在「按行切色（一整行瞬间高亮）」阶段：
1. **缺少逐字覆盖（卡拉 OK 扫色）**：没有做到按演唱进度一个字一个字地柔滑扫过并染上封面主色；
2. **「轻盈渐变」尚未真正实现**：目前仅做了字号与阴影切换，缺少原色 → 高亮色的平滑渐进过渡、入场微弹/上浮、以及更丰富的动效预设。

## 开源生态与技术路线调研（2026）

针对 **lyrics 格式**（LRC / Enhanced LRC / QQ QRC / 网易云 YRC / Apple Music TTML），Web/React 生态最成熟的方案主要有两条路线：

### 路线 A：直接引入成熟歌词动效引擎 —— **Apple Music Like Lyrics (AMLL)**
- 项目：`amll-dev/applemusic-like-lyrics`（`@applemusic-like-lyrics/core` + `@applemusic-like-lyrics/react`）
- 能力：
  - 原生支持 **逐字/音节级卡拉 OK 平滑扫色渐变**（支持自定义过渡羽化宽度、发光、字符轻盈上浮）；
  - 内置弹簧物理滚动（Spring Physics Scroll）与非当前行景深模糊；
  - 自带 LRC / YRC / QRC / TTML / Lys 解析工具，且支持双语翻译与罗马音副行；
  - 浏览器与未来 Tauri WebView 完全通用。
- 注意点：接入时需将其主题变量与 Melo 封面动态色板（`--accent-primary` / 浅色柔光 / 深色沉浸）做好桥接，并确认包体积与 React 19 兼容性。

### 路线 B：轻量自研逐字渐变渲染引擎（零新增重依赖）
- 原理：
  - 解析层：扩展 `apps/web/src/lib/lyrics.ts` 与后端歌词接口，同时支持 **逐字时间轴格式**（Enhanced LRC `<mm:ss.xx>`、YRC、QRC、TTML）以及 **存量普通行级 LRC**；
  - 存量普通 LRC 降级：按当前行总时长与字符权重（中文字/英文词/标点停顿）实时插值行内进度 `0..1`，配合 CSS `background-clip: text` + 柔边线性渐变遮罩，让没有逐字时间戳的老歌也能享受顺滑的「轻盈渐变逐字扫过」；
  - 动效预设层：提供 4~5 套可切换歌词动效（**逐字轻盈渐变** / **字符微弹上浮** / **柔光羽化渐显** / **简约整行**），由 60fps `requestAnimationFrame` 插值驱动（仅播放态运行，暂停零开销），与悬浮歌词组件 `FloatingLyricsSurface` 共用同一套引擎。

### 关于 ASS 字幕格式说明
- ASS 字幕本身确实拥有极强的特效语言（`\k`/`\kf` 卡拉 OK、`\t` 渐变等），但它面向视频帧叠加，缺乏音乐播放器的多行自由滚动、点击跳播、响应式重排与曲库标准格式生态；
- Melo 主力歌词依然锚定 **lyrics 生态格式（LRC / ELRC / YRC / QRC / TTML）**，动效表现层通过上述 Web 渲染引擎实现，不必引入视频字幕渲染器。

## 待确认问题（Discussion Points）

1. **渲染引擎选型**：倾向 **路线 A（引入成熟的 `@applemusic-like-lyrics/react`）**，还是 **路线 B（轻量自研逐字渐变 + 多动效预设，100% 贴合 Melo 封面色板且直接复用到桌面悬浮歌词）**？
2. **存量普通 LRC 处理**：曲库里大多数老歌只有行级 `[mm:ss.xx]` 时间戳，无逐字时间戳时，倾向「**自动按行时长估算进度做轻盈渐变扫过**」，还是「仅真实逐字歌词启用逐字扫色、普通 LRC 用整行颜色柔和渐变」？
3. **内置动效档位**：第一版希望提供哪几种歌词动效切换？（建议：轻盈渐变扫色[默认] / 逐字微弹发光 / 柔光渐显 / 简约）
4. **插件搜词升级**：后续是否顺手让插件中心支持抓取并写回逐字歌词（如 Enhanced LRC / QRC / YRC）？

## Checklist（讨论定稿后再动工）

- [ ] 确认渲染引擎选型（AMLL vs 轻量自研）与普通 LRC 降级策略
- [ ] 扩展歌词数据结构，支持逐字时间轴（Word-level timestamps）与普通行级 LRC
- [ ] 实现真「轻盈渐变」与多档歌词动效（60fps rAF 驱动，暂停零 CPU）
- [ ] 同步适配 `ImmersivePlayer` 与 `FloatingLyricsSurface`
- [ ] 补齐单元测试并通过 `pnpm web:build && pnpm qa`
