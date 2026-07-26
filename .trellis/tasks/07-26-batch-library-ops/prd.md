# 库多选批量入队/入歌单

## 状态
**planning · Wave2 · P2**

## 目标
Songs/Search 支持多选，批量加入队列或静态歌单，减少一首首点。

## In scope
- checkbox 多选 UI + 当前页全选/清除
- 批量 `POST /api/queue/add`、`POST /api/playlists/{name}/add`
- 部分失败结果摘要；空选禁用
- 仅已入库 song_id；目标歌单仅 static

## Out of scope
- 批量删除文件 / organize
- 跨页全库百万级选择
- 多选全部 playNow
- shift/cmd 范围选择（可二期）

## 验收
- [ ] 多选 ≥2 首一键入队（不自动服务器出声）
- [ ] 多选加入指定静态歌单
- [ ] 空选禁用
- [ ] 测试覆盖选择状态与 API 调用
