# 实施：Web session bootstrap

## 步骤
1. 检查 `usePlaybackSync` 启动拉 status 是否完整。
2. 补 queue 面板首屏数据。
3. 加「安静恢复」断言测试。
4. `pnpm --filter @melo/web test`。

## 文件
- `apps/web/src/features/player/usePlaybackSync.ts`
- `apps/web/src/stores/playbackStore.ts`
- Queue 相关组件
