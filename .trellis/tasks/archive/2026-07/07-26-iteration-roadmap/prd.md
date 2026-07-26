# Melo 迭代路线图（Web 验收后）

## 状态
**planning** — 不阻塞已交付能力。实现须对各子任务 `task.py start`，且子任务 design/implement 可执行。

更新：2026-07-26

## 背景
- 一期 + Web 基本验收已过：点歌即播、浏览器默认出声、三态循环、select/skip 不抢扬声器。
- 旧 post-MVP 树（`07-25-melo-post-mvp-roadmap`）已 completed 归档。
- 本树跟踪 **验收后下一阶段**：稳听感 → 库即真相 → 管理深度 → 扩展与壳。
- 一页备忘：`docs/roadmap-post-web-basic.md`。

## 父任务职责
- 任务地图 / Wave 分期 / **跨任务契约**
- **不写业务代码**
- 子任务 start 前须有可执行 design + implement

## 活跃任务地图

### Wave 0 — 稳听感（P0–P1）
| 子任务 | 职责 |
|---|---|
| `07-26-web-playback-hardening` | local/remote 语义、重连、进度/切歌边界、回归用例 |
| `07-26-api-contract-ci` | OpenAPI 与 handler 对齐；`docs:api:check` 进日常门禁 |
| `07-26-acceptance-smoke` | 一键起服务 + 固定冒烟剧本 |

### Wave 1 — 库即真相（P1–P2）
| 子任务 | 职责 |
|---|---|
| `07-26-web-session-bootstrap` | Web 打开对齐 session/queue/模式 |
| `07-26-ws-client-library-refresh` | Web 吃 Library/Playlist 事件自动刷新 |
| `07-26-smart-playlist-sync` | smart sync 去 no-op |
| `07-26-library-task-progress-ui` | 扫库/runtime task 进度可见 |

### Wave 2 — 管理深度（P2）
| 子任务 | 职责 |
|---|---|
| `07-26-batch-library-ops` | 多选入队/入歌单 |
| `07-26-web-lyrics-cover` | Web 歌词 + 真封面 |
| `07-26-organize-workflow` | organize preview→apply 日常闭环 |
| `07-26-play-history` | 最近播放/历史 |

### Wave 3 — 扩展与壳（P3）
| 子任务 | 职责 |
|---|---|
| `07-26-official-plugin-providers` | 官方 1–2 能力产品化 |
| `07-26-desktop-tauri-pack` | Tauri 打包可用 |

## 明确不做（本树不建实现任务）
| 项 | 处理 |
|---|---|
| Auto-tag / MusicBrainz | 保持取消 |
| Beets 查询/模板完整兼容 | 保持取消 |
| 默认 `melo db reset` | 永不默认纳入 |

## 跨任务契约（摘要）
详见 `design.md`。硬约束：
1. **出声语义表**：`play`/`queue/play` 可出声；`skip-*`/`queue/select`/`insert` 默认不启动服务器出声（Web local 依赖）。
2. **权威快照**：daemon `PlayerSnapshot` 仍为 remote 权威；local 模式下进度以 HTMLAudio 为准，命令回写后短保护窗防回跳。
3. **事件**：库/歌单变更必须走现有 `EventBus`，禁止各客户端私自轮询拼真相。
4. **文件归属**：见 implement 所有权表；共享文件按枚举/路由块拆分，禁止跨任务改无关块。

## 验收（规划层）
- [x] 全部子任务创建并挂父任务
- [x] 每子任务 prd/design/implement 齐全可开工
- [x] 推荐顺序写入父 implement
- [x] 一页备忘落地 `docs/roadmap-post-web-basic.md`
- [x] 与旧树无重复「再实现一遍」已交付项
