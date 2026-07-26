# 实施：库多选批量入队/入歌单

## 依赖
- 后端已具备：`POST /api/queue/add`、`POST /api/playlists/{name}/add`。
- 不改出声语义表。

## 步骤
1. [x] 审计 queue/playlist 批量 API
2. [x] TrackRow 选择态 checkbox（不触发 onPlay）
3. [x] SongsPage / SearchPage selection + BatchSelectionBar
4. [x] 批量入队：`buildQueueItemsForSongs` + `addQueueItems`（上限 100，并发 5）
5. [x] 批量入歌单：仅 static；smart 不出现在下拉
6. [x] 空选 disabled；全选当前页 / 清除
7. [x] 测试：helpers + TrackRow 勾选 + Songs 批量 mock API
8. [ ] 手动浏览器（可选）

## 主要文件
| 路径 | 动作 |
|---|---|
| `apps/web/src/components/TrackRow.tsx` (+ css) | 选择态 |
| `apps/web/src/features/library/SongsPage.tsx` | 多选 + 工具条 |
| `apps/web/src/features/library/SearchPage.tsx` | 同上 |
| `apps/web/src/features/library/BatchSelectionBar.tsx` | 新增 |
| `apps/web/src/features/library/batchSelection.ts` | 纯函数 |
| `apps/web/src/features/library/batchSelection.test.tsx` | 用例 |

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/features/library
# 25 passed
```

## 完成定义
- [x] 多选 ≥2 一键入队且不调 play
- [x] 多选加入指定静态歌单
- [x] 空选禁用；smart 不可作为目标
- [x] 测试覆盖选择态与 API mock
- [x] 无出声语义回退
