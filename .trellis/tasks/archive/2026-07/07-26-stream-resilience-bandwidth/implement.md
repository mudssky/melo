# 实施：Stream 韧性

## 步骤
1. [x] Range 审计：`library_stream` 已有 206/416 测 + 文档 `docs/stream-range-and-resilience.md`
2. [x] `localAudio`：错误退避 200/1s/3s；401/403/404 不盲重试；`retryLoad`
3. [x] PlayerBar stream 错误条 + 重试；`useLocalAudio` 暴露 phase/error
4. [x] stream handler 注释 max_bitrate / Range
5. [x] `streamResilience.test.ts` 7 绿

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/features/player/streamResilience.test.ts
# 7 passed；helpers 仍绿
```

## 完成定义
- [x] 失败可见 + 可重试
- [x] 401 不盲重试
- [x] Range 有测+文档
- [x] 好路径无额外强延迟
