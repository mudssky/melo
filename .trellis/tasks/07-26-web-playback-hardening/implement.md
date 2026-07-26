# 实施：Web 播放状态机硬化

## 步骤
1. 通读 `playNow.ts` / `localAudio.ts` / `usePlaybackSync.ts` / `playbackStore.ts`，画出事件表对照父 design。
2. 列出仍可能回跳的路径（WS apply、mode 切换、loadSong 竞态），逐条修。
3. 补 `player.helpers.test.ts` 与必要时 `AppShell`/`PlayerBar` 测。
4. `pnpm --filter @melo/web test && typecheck`。
5. 更新本任务 implement 勾选；不改无关 API。

## 主要文件
- `apps/web/src/features/player/**`
- `apps/web/src/stores/playbackStore.ts`
- `apps/web/src/app/AppShell.test.tsx`（若涉及）

## 完成定义
PRD 验收项全勾；无新 flaky。
