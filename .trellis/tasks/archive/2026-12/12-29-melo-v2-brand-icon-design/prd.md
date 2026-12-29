# Melo 品牌图标与多端 App Icon 设计（规划讨论）

## 背景与现状盘点

- 当前 Web 端仅有一个临时占位图标 [icon.svg](file:///home/mudssky/projects/dev-workspace/apps/melo/apps/web/public/icon.svg)（深灰圆角底 + 细金圈 + 几何字母 `M`），缺乏辨识度与体系化的品牌视觉；
- 即将进入 `v2.3` 的 **Tauri v2 桌面端打包与发布阶段**，桌面端需要一整套规范的品牌图标资产（macOS Dock squircle 视觉安全边距、Windows `.ico` 多尺寸、Linux `.png`、系统托盘单色/模板图标，以及 Web favicon / PWA icon）。

## 设计目标

1. 产出风格统一、在小尺寸（16×16 托盘 / 浏览器标签页）和大尺寸（512×512 macOS Dock / 启动页）下都清晰锐利的 Melo 品牌标识；
2. 保证在浅色桌面壁纸、暗色桌面壁纸、macOS 浅/深菜单栏与 Windows 任务栏下均有良好对比度；
3. 先产出 3~4 套不同视觉方向的矢量候选方案，通过 HTML 多端预览（浏览器标签页 / macOS Dock / Windows 任务栏 / 托盘 / 启动页）评审定稿后，再生成全套多尺寸资产。

## 已确认决策（2026-12-29 Askify 评审定稿）

1. **核心视觉隐喻**：采用 **方案 D「双音连符 · Beamed Notes M」**——围绕 `Melo = Melody（旋律）`，用两枚连音八分音符的竖杆、音符头与中央 V 形折梁构成清晰标准的 `M` 字轮廓，兼顾旋律识别与强首字母记忆点。
2. **主配色与材质气质**：采用 **银灰监听器材（Studio Silver）**——阳极氧化银灰金属底板（`#F1F3F6` → `#DCE0E6` → `#C5CBD4`）+ 深石墨炭黑（`#242830` → `#0E1014`）主音符 `M` + 暖古铜金（`#C88329` / `#B57420`）折梁与右音符头点缀，贴合高音质监听工作台调性。
3. **多端策略**：共用核心符号，按端做容器适配：
   - **桌面 App Icon**：macOS `.icns` 保留约 10% squircle 安全边距；Windows `.ico` 与 Linux `.png` 采用紧凑饱满边距；
   - **Web Favicon / PWA**：紧凑无大留白 SVG + `apple-touch-icon`（180×180）与常规/maskable PNG 兜底，并同步替换侧边栏硬编码文字 `M` 为 `<BrandMark />`；
   - **系统托盘 Tray Icon**：独立纯单色极简剪影版（去底框与细装饰，macOS 开启 Template Image 自动随菜单栏反色）。
4. **候选预览页归档**：
   - 首轮 5 方案对比：`apps/melo/.trellis/tasks/12-29-melo-v2-brand-icon-design/icon-candidates.html`（Askify `ask-20261229-005`）
   - 精修 D1~D4 对比：`apps/melo/.trellis/tasks/12-29-melo-v2-brand-icon-design/icon-refine-d.html`（Askify `ask-20261229-006`，最终确认沿用初版「方案 D × Studio Silver」）

## Checklist（评审定稿后执行）

- [x] 确认视觉隐喻、主配色气质与多端图标策略（初版方案 D · 双音连符 M + 银灰监听器材 Studio Silver）
- [x] 输出矢量候选与精修母版对比页（已通过 Askify `ask-20261229-005` / `ask-20261229-006` 完成直选定稿）
- [x] 更新 `apps/web/public/icon.svg`、`favicon`/PWA 图标（`icon-192.png`、`icon-512.png`、`icon-maskable-512.png`、`apple-touch-icon.png`）、`index.html`、`manifest.webmanifest` 与侧边栏 `<BrandMark />`
- [x] 生成 `src-tauri/icons/` 全套多尺寸资产（含 macOS ~10% 安全边距 `icon.icns`、Windows 多帧 `icon.ico`、Linux/Store `*.png` 及单色系统托盘 `tray-icon.*`）
- [x] 完成 Web 构建、产物容器/像素校验与全量 `pnpm qa` 验收

## 实际交付与验证证据

- **交付内容**：
  - Web 资产与入口：`apps/web/public/icon.svg`、`icon-192.png`、`icon-512.png`、`icon-maskable-512.png`、`apple-touch-icon.png`、`apps/web/index.html`、`apps/web/public/manifest.webmanifest`
  - 共享组件：`apps/web/src/components/BrandMark.tsx`，替换 `apps/web/src/App.tsx` 侧边栏硬编码文字 `M`
  - Tauri 多端与托盘资产：`src-tauri/icons/icon.icns`（Apple HIG ~10% 安全边距）、`icon.ico`（6 帧）、`icon.png`、`32x32.png`、`64x64.png`、`128x128.png`、`128x128@2x.png`、Store `Square*Logo.png` / `StoreLogo.png`、`tray-icon.svg`、`tray-icon-template.png`、`tray-icon-template@2x.png`、`tray-icon-light.png`、`tray-icon-dark.png`
- **验证结果**：
  - `file` 校验全部 PNG / `.ico` / `.icns` 像素尺寸与容器格式，并目视核对渲染主图与 `apple-touch-icon.png` 清晰无锯齿；
  - `pnpm web:build` 通过（`tsc --noEmit && vite build`）；
  - `pnpm qa` 全绿通过（Biome format/lint、TS typecheck、Vitest 17 + 52 passed、`cargo fmt`、`cargo clippy -D warnings`、`cargo nextest` 497 passed / 2 skipped、`docs:api:check`）。
- **遗留事项**：当前无头 Linux 宿主机缺少 GTK3/Pango 系统库（`pango.pc` / `gdk-3.0.pc`），未在本机执行 `tauri build`；桌面打包后的实机系统图标目视验收随 `12-29-melo-v2-tauri-desktop` / 发布 CI 流程一并核对。
- **规范**：无需更新 — `task spec match --git-diff` 未命中活跃工程规范；本次交付为品牌图标静态视觉资产与轻量展示组件 `<BrandMark />`，不引入新的跨模块工程规则。
