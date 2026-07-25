# WebUI 伞形 — 技术设计

## 信息架构
```
AppShell
├── Nav: Library | Playlists | Queue | Settings
├── Main: 路由页面
└── PlayerBar: 全局（web-player-shell）
```

## 模块边界
| 包内目录（建议） | 归属任务 |
|---|---|
| `web/src/app` 路由/layout | scaffold |
| `web/src/api` client + types | scaffold |
| `web/src/features/library` | web-library |
| `web/src/features/playlist` `queue` | web-playlist-queue |
| `web/src/features/player` | web-player-shell |
| `web/src/features/settings` | web-settings-i18n |

## 状态管理
- 服务端状态：TanStack Query（或等价）拉 REST  
- 播放态：WS 单例 store（Zustand/Jotai/Context 择一，scaffold 定）  
- 不把 queue 权威放在前端

## 后端依赖
- 已有：`/api/library/*` `/api/playlists/*` `/api/queue/*` `/api/player/*` `/api/ws/*`  
- 缺口：库变更推送 → `ws-library-playlist-broadcast`（Web 可先轮询降级）

## 安全
- 开发默认连 `127.0.0.1`  
- 文档说明勿无鉴权暴露公网  

## 测试
- 单元：client 序列化、reducer  
- 组件：关键列表/播放按钮  
- 可选 Playwright 冒烟（后置）
