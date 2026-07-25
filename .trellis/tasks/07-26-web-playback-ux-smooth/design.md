# Design — Web 播放 UX 丝滑化

## Architecture

```text
Library TrackRow
  ├─ primary click → playNow(song)     // 编排层
  └─ + button     → addToQueue(song)   // 仅 append

playNow 编排（daemon 权威队列）
  snapshot → dedupe index?
    yes → POST /api/queue/play
    no, empty → POST /api/queue/add → play 0
    no → POST /api/queue/insert@current → play insertIndex
  → applySnapshot
  → if mode local: localAudio.loadSong + play

Playback display
  mode local  → HTMLAudio.currentTime (existing)
  mode remote → interpolate(anchorSnapshot, wallClock) + WS/HTTP correct
```

## Module boundaries

| 模块 | 职责 | 不做什么 |
|------|------|----------|
| `TrackRow` | 主 click / + / 详情 三分离 | 不知 queue 算法 |
| `playNow.ts`（新，web） | Insert-as-current 纯函数 + API 编排 | 不直接碰 DOM audio |
| `queue.ts` | 补 `insertQueueItem` / 可选 `addQueueItems` | — |
| `playbackStore` | mode 默认 local + 可选 persist；remote 插值状态 | 不发 HTTP |
| `usePlaybackSync` / PlayerBar | remote 插值驱动显示 | 不改队列 |
| `domain/player` | 仅当实测 progress 环失效时修 | 不改队列语义除非 bug |

## Play Now 索引约定

记 `cur = snapshot.current_index ?? 0`（无 current 且非空：插到 0 并 play 0 也可；空队列走 add）。

| 情况 | 动作 |
|------|------|
| `song_id` 在 `queue[i]` | `play(i)` |
| `queue_len == 0` | `add([item])` → `play(0)` |
| 否则 | `insert(cur, item)` → `play(cur)` |

域行为（已有）：`insert` 在 `index <= current_index` 时 `current_index += 1`（旧曲右移）；随后 `play(cur)` 指向新曲。

**Add to Queue**：只 `add`（append），**不** `play`。

## Remote 进度插值

状态：

```ts
type PositionClock = {
  anchorSeconds: number
  anchorAtMs: number
  playing: boolean
  snapshotVersion: number
}
```

- 每次权威快照（WS/HTTP/命令回包）：重置 anchor。
- 显示：`playing ? anchorSeconds + (now - anchorAtMs)/1000 : anchorSeconds`，clamp 到 duration。
- pause / stop / seek 命令回包后强制重置；seek 预览期仍用现有 `seekPreviewSeconds`。
- 不依赖 60fps store 订阅时可 rAF 写到轻量 `displayPosition` ref/state，避免每帧重渲染整树（PlayerBar 局部即可）。

## Default mode

- `playbackStore` initial `mode: 'local'`。
- `localStorage` key 如 `melo.playbackMode`：`setMode` 时写入；hydrate 时读取（非法值回退 local）。
- 首次无 key → local。

## Progress 稀疏排查（实现序）

1. 浏览器 Network/WS：playing 10s 内快照帧间隔。
2. 若 WS 正常 ~0.5s 仍 UI 大跳 → 纯前端未用中间帧或被盖写（先修插值与订阅）。
3. 若 WS 本身 >5s → 查 `refresh_progress_once`：`current_position()`、playback_state、daemon 是否 `start_progress_loop`、backend 实现。
4. 最小后端修：保证 playing 时有可用 position 且 publish；不改公开 API 形状。

## Compatibility

- 不破坏现有 `/api/queue/*` 契约。
- CLI/TUI 行为不变（除非修 progress 环，属修复）。
- `TrackRow` props：`onAddToQueue` 保留；新增 `onPlay`（主区）；主区不再触发 add。

## Rollback

- feature 集中在 `apps/web`；后端仅 bugfix 可独立 revert。
- mode 默认可通过 localStorage 或一键切 remote 恢复旧听感路径。
