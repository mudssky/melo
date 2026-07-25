# WebUI 遥控端（React）

## 状态
**planning / post-MVP · 重点**  
伞形任务：本身不写业务页面，由 5 个子任务交付。

## 目标
用 **React + Vite + TypeScript** 做浏览器 **遥控客户端**：浏览库/歌单、管理队列、控制 **daemon 本机播放**。  
**不做** 浏览器内解码播放（见 `07-25-browser-local-playback`）。

## 体验方向
- **仿 APlayer**：底部播放器壳（封面、进度、控件、可展开列表、粉强调色）
- 上方为库/歌单工作区（暗色 OLED）
- 详见 `design-system.md`

## 技术栈（约定）
- React + TypeScript + Vite
- pnpm workspace 子包（路径在 scaffold design 敲定，建议 `web/`）
- Vitest + Testing Library；Biome + tsc
- 数据：OpenAPI typed client；播放态 WebSocket

## 子任务拆分

| ID | 交付 |
|---|---|
| `07-25-web-scaffold` | 工程骨架 + API client + 布局壳 |
| `07-25-web-library` | 库与搜索 |
| `07-25-web-playlist-queue` | 歌单与队列 |
| `07-25-web-player-shell` | 播放器底栏 + WS |
| `07-25-web-settings-i18n` | 设置与 i18n |

## 用户故事（整体）
1. 打开 WebUI，配置 daemon 地址，看到连接状态  
2. 浏览 Songs/Artists/Albums，搜索曲目  
3. 管理歌单并 load 到队列  
4. 底栏 play/pause/next/prev/seek（遥控）  
5. 界面中/英（与 `cli.locale` 或独立 web locale）

## 验收（伞形）
- [ ] 五子任务全部完成或明确裁剪  
- [ ] `pnpm qa`（含 web 包）通过  
- [ ] 局域网可访问（开发 proxy 或静态托管说明）
- [ ] 播放器壳在布局/交互上可识别为 APlayer 取向（对照 design-system 清单）  
- [ ] 文档：如何 `daemon start` + 打开 WebUI  

## 非目标
- 浏览器本地播放  
- auto-tag / beets 完整兼容  
- 替换 TUI  

## 来源
设计 §2 web 后续、§14.2 Web 前端、§16.5 Vitest；用户指定 React 栈与拆分。  
更新：2026-07-25
