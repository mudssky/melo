# 设计：库多选批量入队/入歌单

## 1. 目标与决策
Songs / Search（可选专辑下钻二期）支持 **checkbox 多选**，工具条一键：
- 批量加入队列（不自动出声）
- 批量加入指定 **静态** 歌单

**优先复用已有批量 body**，避免 N 次往返：
- 队列：`POST /api/queue/add` 已接受 `items: QueueItem[]`（见 `src/api/queue.rs` / `apps/web/src/api/queue.ts`）。
- 歌单：`POST /api/playlists/{name}/add` 已接受 `song_ids: Vec<i64>`（见 `src/api/playlist.rs`）。

本任务 **默认不扩展后端**；若发现前端缺 path 导致无法组 `QueueItem`，则对选中 id **批量 `fetchSongDetail` 或新增轻量 batch-meta API**（仅当 N 次详情成为瓶颈时再开小接口，design 允许但优先前端聚合）。

## 2. UI 方案
- `TrackRow` 增加可选 `selected` / `onToggleSelect`；左侧 checkbox，点击不触发 play。
- `SongsPage` / `SearchPage` 持有 `Set<number>` 选择集；路由离开清空。
- 库布局顶或列表上工具条：`加入队列` / `加入歌单…` / `清除选择`；`selected.size===0` 时按钮 disabled。
- 加入歌单：复用 `SongPicker` 反向模式或简单 playlist 下拉（仅 static kind；smart 禁用并提示「请 sync 规则」）。
- 部分失败：前端汇总「成功 a / 失败 b + 首条错误」toast；后端若整批原子失败则整批回滚文案。

## 3. 出声语义
- 批量入队 = `queue/add` only → **不** `play` / **不** `select` 整批。
- 单曲 playNow 仍走既有 `executePlayNow`（insert+select，local 浏览器出声）；多选不提供「全部 playNow」一期（易炸队列），明确非目标。

## 4. 数据流
```
选中 song_ids
  → add：map → QueueItem{song_id,path,title,duration} → addQueueItems(items)
  → playlist：addSongsToPlaylist(name, song_ids)
  → 成功后清空选择；playlist mutation 已有 invalidate
```

## 5. 边界
- 仅已入库 id；跨页「全库全选」不做。
- 不做批量删文件 / 批量 organize。
- shift/cmd 范围选择可二期；一期 checkbox + 全选当前页即可。

## 6. 无障碍
- 工具条按钮 min 触控 44px；`aria-live` 报选中计数。
- checkbox 与主播放 button 分离，避免嵌套 interactive。

## 7. 风险
| 风险 | 缓解 |
|---|---|
| 大批量详情请求 | 限制单次提交上限（如 100）并提示 |
| smart 歌单误加 | UI 过滤 kind!==static |
| 与 playNow 手势冲突 | checkbox 独立 hit 区 |
| 选择集泄漏跨页 | 路由 unmount 清空 |
