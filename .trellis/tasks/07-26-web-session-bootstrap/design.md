# 设计：Web session bootstrap

## 1. 目标与决策
浏览器打开/刷新后，**队列、当前曲、模式、（remote）位置**尽快与 daemon session 对齐，减少「空队列幻觉」。  
后端 `PlayerSessionStore` + `restore_last_session` **已存在**——Web **只消费** HTTP/WS 快照，不另造浏览器权威 queue，不改 schema（除非恢复 bug）。

## 2. 现状
- `usePlaybackSync`：挂载 `pollOnce` → `fetchPlayerStatus` → `applySnapshot`；同时 `connectPlayerWs` + 3s 降级轮询（`apps/web/src/features/player/usePlaybackSync.ts`）。
- `playbackStore` 持 snapshot（含 queue、current_song、mode 字段）。
- Queue UI：`QueueSheet` 读 store。

缺口可能在于：首屏 status 与 queue 展示时序、空 session 文案、local 模式误 `play()`、WS 首包与 HTTP 双写抖动（依赖 Wave0 hardening 保护窗）。

## 3. UI / 行为
| 场景 | 行为 |
|---|---|
| 有持久 session | 首屏显示 queue + current 元数据 |
| local 模式 | **安静恢复**：不自动 `HTMLAudio.play()`；用户点播放/playNow 再出声 |
| remote 模式 | 跟随 snapshot `playback_state`；不在 Web 抢服务器 play |
| 空/损坏 session | EmptyState 文案；不伪造成「加载中」永久转圈 |
| WS 后到 | applySnapshot 与 hardening 保护窗共存；bootstrap 不清用户 seek |

## 4. 数据源
1. `GET /api/player/status`（启动必拉）
2. `/api/ws/player` 快照流
3. 不读 localStorage 当 queue 真相（连接配置除外）

## 5. 与其它任务
- **hardening**：保护窗/重连；本任务不重写命令层。
- **acceptance-smoke**：HTTP 侧可先 clear/add；bootstrap 测 Web。
- **remote multi-device**：多客户端隔离是另一棵树；本任务单 daemon 单会话语义。

## 6. 边界
- 无多端协同编辑 queue。
- 无大迁移 PlayerSession 表。
- 默认不自动外放。

## 7. 风险
| 风险 | 缓解 |
|---|---|
| 双写抖动 | hardening 保护窗；bootstrap 只 apply 完整 snapshot |
| 自动出声惊吓 | local 禁止隐式 play；测断言 |
| status 慢空白 | 骨架屏/「同步中」短态，超时错误可点重试 |
| 损坏 id | 后端已过滤则 UI 显示剩余；否则降级空态 |
