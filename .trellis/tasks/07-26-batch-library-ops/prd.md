# 库多选批量入队/入歌单

## 状态
**planning · Wave2 · P2**

## 目标
Songs/Search（及可选专辑下钻）支持多选，批量加入队列或歌单，减少一首首点。

## In scope
- 多选 UI（shift/cmd 范围可二期，先 checkbox）
- 批量 `queue/add`、`playlists/{name}/add`
- 部分失败时的结果摘要
- 权限：仅已入库 song_id

## Out of scope
- 批量删除文件
- 跨页全库百万级选择优化（可后做）

## 验收
- [ ] 多选 ≥2 首一键入队
- [ ] 多选加入指定静态歌单
- [ ] 空选禁用
- [ ] 测试覆盖选择状态与 API 调用
