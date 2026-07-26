# 实施：库多选批量入队/入歌单

## 依赖
- 后端已具备：`POST /api/queue/add`（多 items）、`POST /api/playlists/{name}/add`（多 song_ids）。
- 前端已有：`addQueueItems`、`addSongToQueue`、playlist mutations、`TrackRow`、`SongsPage`/`SearchPage`。
- 建议 Wave1 `ws-client-library-refresh` 已可刷新列表（非硬依赖）。
- 不改出声语义表。

## 步骤
1. 审计 `apps/web/src/api/queue.ts` / `playlist.ts`：确认批量 API 类型与错误 envelope。
2. 扩展 `TrackRow`：可选选择态 props；样式与主播放区分；单测勾选不触发 onPlay。
3. 在 `SongsPage` / `SearchPage`（及 `LibraryLayout` 若放工具条）实现 selection state + 工具条。
4. 批量入队：对选中 id 组装 `QueueItem[]`（缺 path 时 `fetchSongDetail` 或批量缓存）；调用 `addQueueItems`；上限与错误摘要。
5. 批量入歌单：拉 static 列表 → 选目标 → `POST .../add`；成功 invalidate（复用现有 mutation）。
6. 空选 disabled；「全选当前页 / 清除」。
7. 测试：`library.test.tsx` / 新 `batchSelection` 测选择状态与 mock API 调用次数。
8. 手动：Songs 勾 3 首入队；再入静态歌单；smart 不可选。

## 主要文件
| 路径 | 动作 |
|---|---|
| `apps/web/src/components/TrackRow.tsx` (+ css) | 选择态 |
| `apps/web/src/features/library/SongsPage.tsx` | 多选 + 工具条 |
| `apps/web/src/features/library/SearchPage.tsx` | 同上 |
| `apps/web/src/features/library/LibraryLayout.tsx` | 可选抬升工具条/context |
| `apps/web/src/features/library/library.test.tsx` | 用例 |
| `apps/web/src/api/library.ts` / `queue.ts` / `playlist.ts` | 必要时 helper |
| `apps/web/src/features/playlists/*` | 仅复用列表/下拉，不改 smart sync |

## 验证
```bash
pnpm --filter @melo/web test -- library.test
# 或 vitest 路径过滤
pnpm --filter @melo/web exec vitest run src/features/library
```
手动：浏览器勾选 ≥2 → 入队看 QueueSheet；入歌单看详情成员。  
涉及 API 形状变更时才 `pnpm docs:api:check`（本任务默认不改后端）。

## 风险
- 详情 N+1：加并发上限或后续 batch-meta；文档记已知限制。
- 误用 play 批量：代码审查禁止循环 `playQueueIndex`。

## 完成定义
- [ ] 多选 ≥2 一键入队且不出声
- [ ] 多选加入指定静态歌单
- [ ] 空选禁用；smart 不可作为目标
- [ ] 测试覆盖选择态与 API mock
- [ ] 无出声语义回退
