# WebUI 伞形 — 技术与体验设计

## 状态
**planning 设计基线已定**（2026-07-25）  
体验方向：**仿 APlayer 的播放器壳** + 暗色库管理应用壳。  
实现栈：React + Vite + TypeScript + Vitest + Biome + Lucide。

## 权威文档
- **视觉/交互 SoT**：[`design-system.md`](./design-system.md)（APlayer 取向 + token + 布局）  
- **产品范围**：[`prd.md`](./prd.md)

## 1. 体验原则（APlayer → Melo）

| APlayer | Melo WebUI |
|---|---|
| 页面挂件播放器 | **全局 PlayerBar** 固定底栏 |
| 封面 + 标题 + 进度 + 控件 | 同构；进度可 seek 到 daemon |
| 列表展开 | QueueSheet / 当前播放列表 |
| 本地 HTML5 audio | **默认遥控 daemon**；本地解码后置 |
| 粉强调色 | `--accent: #EA4C89` |
| 轻量、少装饰 | 暗色 OLED 背景 + 克制阴影 |

**一句话**：打开 Melo Web，底部「就是一个长大了的 APlayer」，上面才是库与歌单工作区。

## 2. 信息架构

见 `design-system.md` §4 / §11。

```
AppShell
├── TopBar（搜索、连接状态）
├── Nav（sidebar / bottom tabs）
├── Main（library | playlists | settings）
└── PlayerBar（APlayer-like，全局）
    └── QueueSheet（可展开）
```

## 3. 模块与任务映射

| 目录（建议 `web/src/...`） | 任务 | 设计重点 |
|---|---|---|
| `app/` 路由布局 | web-scaffold | shell、token CSS 变量、暗色主题 |
| `api/` client | web-scaffold | ApiResponse、baseURL |
| `features/library` | web-library | TrackRow、虚拟列表、搜索 |
| `features/playlist` `queue` | web-playlist-queue | CRUD、load、危险确认 |
| `features/player` | web-player-shell | **APlayer 壳全套**、WS |
| `features/settings` | web-settings-i18n | 连接、locale |

## 4. 状态管理

- REST：TanStack Query（推荐）或等价  
- 播放快照：单一 store，**只接受 WS/HTTP 权威**，UI 乐观更新可回滚  
- 不在前端持久化 queue 权威（服务端 `queue-persistence` 任务负责）

## 5. 播放模式

```
mode: 'remote' | 'local'   // 一期只实现 remote
```

- `remote`：按钮 → HTTP；进度 ← WS  
- `local`：后置任务；可共用 PlayerBar 皮肤  

## 6. 后端依赖与降级

| 能力 | 依赖 | 降级 |
|---|---|---|
| 库列表 | `/api/library/*` | 空态引导 CLI scan |
| 歌单/队列 | playlists/queue API | 错误 toast |
| 播放控制 | player API | 禁用 PlayerBar |
| 实时进度 | playback WS | 3s 轮询 status |
| 库变更推送 | 未来 broadcast 任务 | 手动刷新 / 轮询 |

## 7. 安全与部署

- 开发：Vite proxy → `127.0.0.1:38123`  
- 生产：静态资源 + 同源反代；**禁止**默认无鉴权公网暴露 daemon  
- Settings 里 daemon URL 存 localStorage  

## 8. 测试与 a11y

- 组件：PlayerBar 键盘 seek、Play aria-label  
- 列表：虚拟列表性能测试可选  
- 对照 `design-system.md` §12 清单  

## 9. 明确非目标（设计阶段）

- 嵌入 APlayer.js 依赖  
- 浏览器本地播放一期  
- auto-tag / beets 完整兼容 UI  
- 重做 TUI 视觉  

## 10. 开放问题（实现 scaffold 前拍板）

1. 包路径：`web/` vs `apps/web`（默认 **`web/`**）  
2. 路由：react-router v7  
3. UI 基元：自研 + Tailwind 或 CSS modules（默认 **CSS variables + 轻量模块**，可加 Tailwind 若 monorepo 已惯用）  
4. 是否一期做浅色主题（默认 **否，仅暗色**）  

## 修订记录
- 2026-07-25：用户指定仿 APlayer；写入 design-system 与本文件。
