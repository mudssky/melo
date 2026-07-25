# Web 前端遥控客户端

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §2、§14.2、§16.5  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P2

## 目标
提供浏览器端遥控 UI：浏览库/歌单/队列、控制本机 daemon 播放。

## 范围

### In scope
- SPA（建议 Vite + 现有 Vitest 基线）
- 对接既有 HTTP API 与播放态 WS
- CORS/鉴权策略（至少局域网可用）
- 与 help-i18n 或前端 i18n 的语言切换

### Out of scope
- 浏览器内解码播放（见 browser-local-playback）
- 替代 TUI
- 完整 redesign 后端 API

## 验收草案
- [ ] 浏览器可完成 scan 结果浏览、playlist load、play/pause/next
- [ ] 播放实际发生在 daemon 本机后端（mpv/rodio）
- [ ] 基础 E2E 或组件测试（Vitest）

## 可能涉及文件
- `（新前端包，路径待 design 定）`
- `src/daemon/server.rs CORS`
- `docs/openapi`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
