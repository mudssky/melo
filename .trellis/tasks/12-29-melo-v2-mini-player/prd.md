# 桌面端悬浮迷你播放模式（Mini Player）

## Goal

Tauri v2 桌面端无边框置顶迷你悬浮胶囊：左侧圆形封面外圈环绕播放进度环，静默态右侧单行实时滚动歌词，鼠标悬浮平滑切换收藏/上一首/播停/下一首/播放列表/关闭。

## Confirmed Window Architecture (2026-12-29)

- **统一采用 React + TypeScript 渲染**（复用 `apps/web` 的 `playerStore`、`lyrics.ts` 与 `tokens.css` 换肤体系，不手写第二套纯 HTML）。
- **主窗口 ↔ 迷你模式（单 WebView 变形）**：共用主 WebView，切换迷你模式时由 Tauri 原生调整窗口尺寸与置顶无边框属性，React 切换为 `<MiniPlayer />`，零额外 WebView 内存占用与零状态同步成本。
- **独立桌面悬浮歌词（按需第 2 个透明穿透 WebView）**：仅在开启桌面歌词时创建无边框透明置顶 + 可鼠标穿透（Click-through）的轻量 WebView 窗口，关闭即销毁释放内存，直接挂载与 Web 端共享的 `<FloatingLyricsSurface />`。
