# Web 播放 UX：点歌即播与进度丝滑

## Goal

让 Web 主听感「点得准、跟得上」：

1. 曲目行单击 = 立即播放（Insert-as-current）；加队列只走独立按钮。
2. 进度条按秒连续推进，不再出现「十几秒跳一格、中间秒丢失」。
3. 浏览器默认本地出声（HTMLAudio + stream）；remote 仅作共控可选，且 remote 也不得大步跳变。

## Background

### 验收观察（2026-07-25/26）

- 曲目主区域点击绑定 `onAddToQueue`（`apps/web/src/components/TrackRow.tsx`），与 `+` 重复；无点歌即播。
- remote 默认下 play/pause 钝；进度会同步，但约十几秒大跳一次，中间秒丢失（非完全不动）。
- local 模式与 stream 出声已存在，默认 `mode: 'remote'`，验收走最差路径。

### 仓库证据

| 区域 | 现状 | 锚点 |
|------|------|------|
| 行点击 → 加队列 | 主区 click = add | `TrackRow.tsx` |
| remote 进度 | 只读 `snapshot.position_seconds`，无插值 | `PlayerBar.tsx` / `playbackStore.ts` |
| 后端进度环 | 500ms tick，Δ≥0.25s 才 publish | `service.rs` `refresh_progress_once` |
| WS | `watch::changed` 推快照 | `src/api/ws.rs` |
| local 出声 | 已实现非默认 | `localAudio.ts` / `useLocalAudio.ts` |
| 队列 HTTP | add / insert / play index 已有 | `src/api/queue.rs` |
| Web queue 客户端 | 缺 `insert`；add 在 `library.ts` | `apps/web/src/api/queue.ts` |

### 进度根因分层

1. 前端：remote 不插值 → 推送一稀整秒丢失。
2. 后端/链路：设计 ~0.5s，实测 ~10s+ → 实现期实测钉死（position 源 / WS / 进程）。
3. 产品默认：Web 用 remote 出声，听感受 RTT 与快照粒度约束。

## Requirements

### R1 — 曲目点击语义（P0）

- 主区域/标题单击 → **Play Now（C · Insert-as-current）**。
- `+` → 仅 Add to Queue，不自动播放。
- `i` → 详情，不改变播放（详情内另有播放按钮除外）。
- 主操作与加队列可分别聚焦/激活。

### R2 — Play Now = Insert-as-current（P0，已拍板）

算法（Web 编排，复用现有 HTTP，不新增 daemon 专用 RPC 除非实测需要原子性）：

1. 读当前 `PlayerSnapshot.queue` / `current_index`。
2. 若目标 `song_id` 已在队列 → `POST /api/queue/play { index }`。
3. 若队列空 → `POST /api/queue/add` 一项 → `play index 0`。
4. 否则 → `POST /api/queue/insert` 到 **当前 current_index**（无 current 则 0）→ 再 `play` 该插入 index。  
   域模型：`insert` 在 `index <= current` 时会把旧 current 右移；随后 `play_index(insert_index)` 把新曲设为 current（见 `src/domain/player/queue.rs`）。
5. 成功后 `applySnapshot`；若 `mode === 'local'`，加载对应 stream 并 play。

### R3 — 默认听感 local（P0）

- 默认 `mode: 'local'`；可用 localStorage 记忆用户上次选择。
- 队列/曲目权威仍走 daemon；出声与进度以 HTMLAudio 为准。
- remote 切换文案清晰；回 local 时尽量剥夺 daemon 出声权（沿用/加固现有 pause-daemon 逻辑）。

### R4 — remote 进度不得大步跳变（P0）

- 展示 = 快照锚点 + playing 时本地时钟/rAF 插值；新快照校正。
- 排查并修复 progress 推送稀疏（playing 时位置更新目标 ≤1s，理想对齐 500ms 环）。
- WS 断线轮询路径同样走插值，禁止「只靠稀有 HTTP 状态」裸画。

### R5 — local 控制丝滑（P0）

- local 下 play/pause/seek/音量本地即时；进度连续。
- seek 提交后不被陈旧 daemon position 盖回。

### R6 — 测试与验收（P0）

- 单测：点击语义、Play Now 索引计算、进度插值纯函数、默认 mode。
- vitest 绿；手工：点歌、加队列、local/remote 进度、模式切换。

## Out of Scope

- TUI 进度插值重做（follow-up）。
- 多端共享同一 HTMLAudio 会话。
- 整曲落盘下载缓存（stream/Range 即可）。
- 歌词与进度强绑定动画。
- CORS/baseUrl 开发体验可顺手，不阻塞主验收。

## Acceptance Criteria

- [ ] AC1：单击曲目行 → Insert-as-current 立即播放；已在队列则跳转播放。
- [ ] AC2：`+` 仅加队列，不切换 current（空队列时 add 不自动 play，除非另有产品约定——本任务：**不自动 play**）。
- [ ] AC3：Web 默认 local（或恢复上次 mode）；底栏标明本机浏览器。
- [ ] AC4：local 进度连续，无整十秒级跳跃。
- [ ] AC5：remote 进度不再十几秒一跳；稀疏快照下仍平滑，快照到达可校正。
- [ ] AC6：local play/pause 图标/状态即时，不等待 HTTP。
- [ ] AC7：相关 vitest 通过；关键路径手工可复现通过。

## Key Decisions

| 决策 | 结论 | 来源 |
|------|------|------|
| Play Now 队列语义 | **C · Insert-as-current** | 用户 2026-07-26 |
| 默认出声 | **local** | 用户架构偏好 + 验收 |
| remote | 保留共控 + 必须修跳变 | 用户 |
| 后端专用 play-now RPC | 默认不新增；Web 组合 insert+play；若竞态严重再加 | 规划 |

## Risks

- insert+play 两步非原子：并发其他端改队列可能错 index → 可用 snapshot.version 校验或失败重试一次。
- local/daemon 双状态短暂不一致。
- 若 backend `current_position` 不可用，remote 插值会「假前进」→ 必须同时修推送或 UI 降级提示。
