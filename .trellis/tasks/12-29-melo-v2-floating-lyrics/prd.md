# 独立悬浮歌词组件（已完成并验收）

## Goal

打造一套与容器完全解耦的独立悬浮歌词 React 组件（`FloatingLyricsSurface`），实现「一套代码、两端体验拉满」：
1. **Web 浏览器端**：
   - 页内可拖拽、可调字号（S/M/L）、单双行切换的半透明磨砂悬浮歌词条（位置与偏好持久化）；
   - 在支持 `Document Picture-in-Picture` 的现代桌面浏览器（Chrome / Edge）上，一键弹出系统级置顶独立小窗（切换其他软件或最小化浏览器依然保持桌面悬浮）；
   - 底栏 `PlayerBar` 提供极简「词」开关按钮与 `⌘K` 命令面板入口。
2. **Tauri v2 桌面端无缝复用**：
   - `FloatingLyricsSurface` 不耦合浏览器窗口壳体，后续 Tauri 桌面端按需创建的独立透明穿透 WebView 窗口（`#/lyrics-overlay`）直接挂载同一组件，支持锁定穿透（Click-through）、关即销毁释放内存。

## Checklist

- [x] 拆出纯渲染组件 `FloatingLyricsSurface`（时间轴高亮、单双行、字号、悬浮控制条）
- [x] 实现 Web 壳体 `FloatingLyrics`（自由拖拽 + 边界钳制 + 偏好记忆 + Document PiP 独立置顶窗降级适配）
- [x] 接入 `playerStore` 状态开关、`PlayerBar` 快捷按钮与 `CommandPalette`
- [x] 补齐歌词渲染与状态单元测试，跑通 `pnpm web:build && pnpm qa` 并热更新验证

## Verification Summary (2026-12-29)

- `pnpm web:build && pnpm qa` 全绿（TS 54 passed，Rust 494 passed / 2 skipped，Biome / Clippy 0 warnings，OpenAPI 0 漂移）。
- 已热更新至 `ser8` 的 `melo.service`。
