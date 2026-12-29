# Melo 品牌图标与多端 App Icon 设计（规划讨论）

## 背景与现状盘点

- 当前 Web 端仅有一个临时占位图标 [icon.svg](file:///home/mudssky/projects/dev-workspace/apps/melo/apps/web/public/icon.svg)（深灰圆角底 + 细金圈 + 几何字母 `M`），缺乏辨识度与体系化的品牌视觉；
- 即将进入 `v2.3` 的 **Tauri v2 桌面端打包与发布阶段**，桌面端需要一整套规范的品牌图标资产（macOS Dock squircle 视觉安全边距、Windows `.ico` 多尺寸、Linux `.png`、系统托盘单色/模板图标，以及 Web favicon / PWA icon）。

## 设计目标

1. 产出风格统一、在小尺寸（16×16 托盘 / 浏览器标签页）和大尺寸（512×512 macOS Dock / 启动页）下都清晰锐利的 Melo 品牌标识；
2. 保证在浅色桌面壁纸、暗色桌面壁纸、macOS 浅/深菜单栏与 Windows 任务栏下均有良好对比度；
3. 先产出 3~4 套不同视觉方向的矢量候选方案，通过 HTML 多端预览（浏览器标签页 / macOS Dock / Windows 任务栏 / 托盘 / 启动页）评审定稿后，再生成全套多尺寸资产。

## 待确认问题（Discussion Points）

1. **核心视觉隐喻**：更喜欢哪类意象？
   - **字母 M 变形**：把字母 `M` 与声波 / 律动曲线 / 音符结合（极简现代、识别快）；
   - **唱片 / 唱针极简几何**：黑胶/彩胶圆环 + 精致光晕（音乐播放器属性直白）；
   - **纯抽象声波 / 音叉**：克制的极简声学符号，偏 Studio 专业器材气质。
2. **主配色气质**：
   - **暖金黑胶（Studio Obsidian + 琥珀金）**：呼应 Melo 专业音频监听工具调性；
   - **极光靛蓝 / 柔和紫青渐变**：呼应默认浅色柔光沉浸播放页的清透现代感；
   - **极简黑白 / 银灰金属**：类似 Apple / Teenage Engineering 的克制工业风。
3. **多端一致性**：Web favicon 与 Tauri 桌面端是否共用同一套主图标，系统托盘单独做极简纯单色（macOS Template Image）版本？

## Checklist（评审定稿后执行）

- [ ] 确认视觉隐喻、主配色气质与多端图标策略
- [ ] 输出 3~4 套矢量候选图标及跨平台尺寸预览（可经 Askify 推送直选）
- [ ] 定稿后更新 `apps/web/public/icon.svg`、`favicon` 与 `src-tauri/icons/` 全套多尺寸资产
- [ ] 验证 Web 标签页图标与 Tauri 桌面端打包图标生效
