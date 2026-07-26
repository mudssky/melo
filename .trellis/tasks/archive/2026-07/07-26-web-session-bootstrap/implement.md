# 实施：Web session bootstrap

## 依赖
- 后端 session restore 已在 daemon 启动路径（`src/domain/player/session_store*`）。
- 前端：`usePlaybackSync`、`playbackStore`、`QueueSheet`、`fetchPlayerStatus`（`apps/web/src/api/player.ts`）。
- 建议 Wave0 `web-playback-hardening` 保护窗已合或并行时遵守同一 store 约定。
- 出声表：select/skip 默认不出声；bootstrap 不得调用 `commandPlay`。

## 步骤
1. [x] 审计挂载路径：`AppShell` / root 是否调用 `usePlaybackSync`；首屏是否在 Queue 打开前已 pollOnce。
2. [x] 补齐：status 失败重试按钮；空 queue + 无 current 的 EmptyState。
3. [x] local 安静恢复：确认 `useLocalAudio` / bootstrap **无**隐式 `audio.play()`；加单测或 helper 断言。
4. [x] 若 queue 仅来自 WS 首包延迟：保证 HTTP bootstrap 写入完整 `snapshot.queue`。
5. [x] 可选：显示「已从上次会话恢复」一次性 toast（不吵）——跳过；用 sessionPhase 文案替代。
6. [x] 测试：mock status 有 queue / 空 / 错误；local 模式不触发 play spy。
7. [ ] 手动：daemon 有 session → 刷新 Web → 队列与当前曲可见且无声。

## 主要文件
| 路径 | 动作 |
|---|---|
| `apps/web/src/features/player/usePlaybackSync.ts` | bootstrap 完整性 + retry token |
| `apps/web/src/stores/playbackStore.ts` | sessionPhase / error / retry |
| `apps/web/src/features/player/QueueSheet.tsx` | 空态/加载/失败重试 |
| `apps/web/src/features/player/useLocalAudio.ts` | 安静 load + 恢复进度 |
| `apps/web/src/features/player/PlayerBar.tsx` | 恢复中 UI + 失败重试 |
| `apps/web/src/api/player.ts` | status client（未改） |
| `apps/web/src/features/player/player.helpers.test.ts` | bootstrap 测 |
| `src/domain/player/session_store*` | 只读；bug 才动 |

## 验证
```bash
pnpm --filter @melo/web test
pnpm --filter @melo/web typecheck
# 手动：
# 1) 播几首形成 session 2) 刷新页面 3) 见队列/当前曲 4) 无自动外放
```

## 风险
- 与 hardening 同改 `usePlaybackSync` 冲突 → 按父 implement 所有权协商；本任务只加 bootstrap/空态。
- 回滚：恢复仅 poll+ws 最小逻辑。

## 完成定义
- [x] 有持久 session 时刷新可见队列与当前曲
- [x] 无 session 空态清晰
- [x] 默认不自动外放（local）
- [x] 测试覆盖 bootstrap 成功/空/local 不 play
- [x] 不改 session schema（无 bug 则不动后端）

## Implementation notes (2026-07-26)

### 改动
1. **`playbackStore`**：`sessionPhase`（loading/ready/error）、`sessionError`、`bootstrapRetryToken`；`markSessionReady` / `markSessionError` / `requestBootstrapRetry`；helpers `isEmptyPlayerSession` / `shouldAutoplayOnSessionRestore` / `resolveQueueEmptyMessage`。
2. **`usePlaybackSync`**：独立 HTTP bootstrap effect（可 retry）；WS/poll 成功也 `markSessionReady`；导出 `bootstrapPlayerSession` / `applyHydratedSnapshot`；**从不** `commandPlay`。
3. **`useLocalAudio`**：无 play intent 时 `loadSong(..., false)`，并 seek 恢复进度。
4. **UI**：QueueSheet 同步中/空态/失败重试；PlayerBar 标题/副标题与 session 错误横幅。

### 测试
- `pnpm --filter @melo/web test`：71/71 通过
- `pnpm --filter @melo/web typecheck`：通过

### 未做
- 一次性 toast（用 phase 文案代替）
- 手动 daemon 刷新验收（需运行态）
