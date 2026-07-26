# Melo 后MVP能力路线图

## 状态
**planning** — 不阻塞 MVP。实现须 `task.py start` 并补齐可执行 design/implement。

更新：2026-07-25（砍掉 auto-tag / beets 完整兼容；WebUI 升为 P1 并拆 5 子任务）

## 背景
一期 MVP：`library + playlist + organize + playback + TUI`（设计 §14.1）。
本树跟踪 **post-MVP** 能力；来源主要是 §14.2 非目标中「后续版本仍需要」的项，以及用户指定的重点 **WebUI（React）**。

## 明确不做（本路线图内取消/归档）
| 项 | 处理 |
|---|---|
| Auto-tag / MusicBrainz | 已 `cancelled` 归档，暂不需要 |
| Beets 查询语法完整兼容 | 已归档 |
| Beets 模板语法完整兼容 | 已归档 |
| `melo db reset` | 永不默认纳入 |

## 活跃任务地图

### A. WebUI 伞形（重点 · P1）
父：`07-25-web-frontend`（React + Vite + TypeScript + Vitest + Biome；**体验仿 APlayer**）

| 子任务 | 职责 |
|---|---|
| `07-25-web-scaffold` | 包脚手架、路由壳、typed API client、CORS/baseURL |
| `07-25-web-library` | 库浏览/搜索 UI |
| `07-25-web-playlist-queue` | 歌单 + 队列管理 UI |
| `07-25-web-player-shell` | 播放器壳 + 播放态 WS（**遥控 daemon 出声**） |
| `07-25-web-settings-i18n` | 设置、连接、界面 i18n |
| `07-25-desktop-tauri-shell` | Tauri 桌面壳（sidecar daemon） |

> **浏览器内解码播放** 不在 WebUI 一期切片：见 `07-25-browser-local-playback`（可后置）。

### B. 平台能力
| 子任务 | 优先级 | 说明 |
|---|---|---|
| `07-25-queue-persistence` | P1 | 重启恢复 queue/会话 |
| `07-25-ws-library-playlist-broadcast` | P2 | 库/歌单变更推送（Web 多标签友好） |
| `07-25-browser-local-playback` | P2 | daemon/browser 双输出中的 browser 端 |
| `07-25-online-lyrics-lrc` | P2 | 在线歌词 + LRC 结构化 |
| `07-25-cover-blob-storage` | P3 | 封面 BLOB |
| `07-25-tui-cover-art` | P3 | TUI 封面 |
| `07-25-plugin-system-wasm` | P3 | Wasm 插件 |
| `07-25-db-query-and-import-cli` | P3 | 安全 query / import 包装 |

## 建议分期
### Phase 2a — Web 遥控可用 + 恢复
1. queue-persistence（可与 Web 并行）
2. web-scaffold → web-library → web-playlist-queue → web-player-shell → web-settings-i18n
3. ws-library-playlist-broadcast（Web 实时性）

### Phase 2b — 浏览器出声
4. browser-local-playback

### Phase 2c — 内容增强
5. online-lyrics-lrc / cover-blob-storage / tui-cover-art

### Phase 3 — 生态
6. plugin-system-wasm / db-query-and-import-cli

## 依赖
```
web-scaffold ──► web-library
             ├─► web-playlist-queue
             └─► web-player-shell ──► web-settings-i18n（可并行于后半）
queue-persistence ── 独立
ws-library-playlist-broadcast ── soft：web 多标签更香
browser-local-playback ── soft after web-player-shell（共享播放 UI 抽象）
```

## 父任务职责
- 地图 / 分期 / 跨任务契约
- 不写业务代码
- 子任务 start 前须有可执行 design

## 验收（规划层）
- [x] **全部活跃任务 prd/design/implement 齐全，可开工**
- [x] 推荐开发顺序写入 `implement.md`
- [x] 取消项已归档
- [x] WebUI 拆为 5 子任务并挂在 web-frontend
- [x] 其余活跃任务 PRD 补强
- [x] React 技术栈写入 Web 契约
