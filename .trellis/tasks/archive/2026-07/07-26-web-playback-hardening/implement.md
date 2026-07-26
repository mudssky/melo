# 实施：Web 播放状态机硬化

## 步骤
1. [x] 通读 `playNow.ts` / `localAudio.ts` / `usePlaybackSync.ts` / `playbackStore.ts`，画出事件表对照父 design。
2. [x] 列出仍可能回跳的路径（WS apply、mode 切换、loadSong 竞态），逐条修。
3. [x] 补 `player.helpers.test.ts` 与必要时 `AppShell`/`PlayerBar` 测。
4. [x] `pnpm --filter @melo/web test && typecheck`。
5. [x] 更新本任务 implement 勾选；不改无关 API。

## 主要文件
- `apps/web/src/features/player/**`
- `apps/web/src/stores/playbackStore.ts`
- `apps/web/src/app/AppShell.test.tsx`（若涉及）

## 完成定义
PRD 验收项全勾；无新 flaky。

## Implementation notes (2026-07-26)

### 修复
1. **`mergeIncomingSnapshot`**：version 门闩 + local 同曲忽略 position + 保护窗内 remote 同曲防回跳。
2. **`applySnapshot`** 走合并逻辑，陈旧 WS 帧静默丢弃。
3. **local 命令**（playNow / next / prev / toggle / play / seek）武装 `armLocalPositionGuard`。
4. **`setMode` 交接**：
   - local→remote：pause HTMLAudio，把浏览器进度写入 snapshot，防双声与进度归零。
   - remote→local：若服务器 playing 则 `loadAndPlay` + seek 接续。
5. **`resolveLocalSongLoadPlan`**：锁住「current_song 变化不盲目 pause」契约。

### 测试
- `pnpm --filter @melo/web test`：65/65 通过
- `pnpm --filter @melo/web typecheck`：通过
- 覆盖：playNow local/remote、skip+stream、mode cycle、reconnect delay、merge/guard、no-blind-pause

### 残余风险
- jsdom 的 HTMLAudio play/pause 能力有限，真实双声/手势窗仍依赖手工/smoke。
- 公开快照无完整 queue song_id 列表：非 current 去重 insert 可能重复入队（既有限制，未改）。
- remote→local 的 `loadAndPlay` 在无用户手势时可能被浏览器 autoplay 策略拒绝（设置页切换场景）。
