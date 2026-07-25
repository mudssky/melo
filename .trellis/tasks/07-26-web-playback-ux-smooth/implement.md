# Implement — Web 播放 UX 丝滑化

## Checklist（建议序）

### 1. 队列客户端 + Play Now 编排

- [ ] `apps/web/src/api/queue.ts`：补 `insertQueueItem(index, item)`；必要时把 add 也归到此文件保持对称。
- [ ] 新增 `apps/web/src/features/player/playNow.ts`：
  - 纯函数 `resolvePlayNowPlan(snapshot, songId) → { kind: 'play'|'add-play'|'insert-play', index }`
  - `executePlayNow(...)` 调 API + `applySnapshot` + local 加载
- [ ] 单测：空队列 / 已在队列 / 插入 current / 无 current。

### 2. TrackRow 与 Library 接线

- [ ] `TrackRow`：主区 `onPlay`；`+` 仅 `onAddToQueue`；避免主区与 + 双触发（`stopPropagation`）。
- [ ] `LibraryLayout` / Songs / Search / 详情：主 click → playNow；+ → 原 add mutation。
- [ ] 文案/a11y：主按钮 aria「播放 …」；+ 仍为「加入队列」。

### 3. 默认 local + 持久化

- [ ] `playbackStore` 默认 `local`；`melo.playbackMode` hydrate/persist。
- [ ] 单测默认值与非法值回退。
- [ ] 确认 `useLocalAudio` 在默认 local 下自动 load stream。

### 4. remote 进度插值

- [ ] 抽出 `remotePositionClock` 纯函数 + PlayerBar/hook 使用。
- [ ] playing 时 rAF 或 250ms tick 刷新显示；快照校正。
- [ ] seek 预览优先；命令中/后不回跳陈旧值。
- [ ] 单测：稀疏快照下时间前进；pause 冻结；seek 重置。

### 5. 进度稀疏根因（并行可测）

- [ ] 手工/脚本观察 WS 间隔；记录结论到 task notes。
- [ ] 若后端问题：修 `refresh_progress_once` / backend position / loop 启动；补 Rust 测若可。
- [ ] 若仅前端：文档化「插值兜底 + 根因已排除后端」。

### 6. local 控制体感

- [ ] 复查 `commandToggle/Play/Pause/Seek` local 分支：UI 状态不依赖 HTTP 往返。
- [ ] local seek 后 remote 快照不得立刻覆盖 local currentTime（ignore stale position 或 version gate）。

### 7. 验证

```bash
pnpm --filter @melo/web test
pnpm --filter @melo/web typecheck   # 若脚本存在
# 后端若改动：
cargo test -p melo --lib player
# 或现有 player/service 测
```

手工（Orca `http://127.0.0.1:5174`，baseUrl 走代理）：

1. 单击歌曲 → 立即播，队列为 insert-as-current。
2. `+` → 只加队不切歌。
3. local 进度连续；play/pause 即时。
4. 切 remote：进度不再十几秒一跳。
5. 刷新后 mode 记忆正确。

## 风险文件

- `apps/web/src/components/TrackRow.tsx`
- `apps/web/src/features/library/*`
- `apps/web/src/stores/playbackStore.ts`
- `apps/web/src/features/player/*`
- `src/domain/player/service.rs`（仅 progress bugfix）

## 非目标（实现时勿膨胀）

- 新 daemon `POST /api/queue/play-now`（除非两步竞态必须）
- TUI 大改
- 重做整站播放器视觉
