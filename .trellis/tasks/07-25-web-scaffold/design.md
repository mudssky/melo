# WebUI 脚手架 — 设计

## 必须落地
1. `web/` 包 + Vite React-TS
2. 全局 CSS 变量：完整复制 `design-system.md` §5 token
3. AppShell 布局骨架（TopBar / Sidebar / Main / **空 PlayerBar 占位高度**）
4. 暗色默认主题 class `theme-dark`
5. Lucide 图标依赖
6. API client + proxy
7. 路由空页

## 占位高度
PlayerBar 预留 `72–88px`，避免后续布局 CLS。

## 参考
- 伞形 design / design-system
