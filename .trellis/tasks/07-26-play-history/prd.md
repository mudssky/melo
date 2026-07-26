# 最近播放与播放历史

## 状态
**planning · Wave2 · P2**

## 目标
记录听过的曲子，提供「最近播放」入口与简单历史列表，便于续听。

## In scope
- SQLite `play_history`（或每歌一行 upsert）
- 写入：current 切换；去重窗口
- `GET /api/library/recent`
- Web 最近页 + 入队/playNow
- 上限（如 500）与清理

## Out of scope
- 听歌社交/scrobble 网络
- 跨设备云同步
- 改 session/queue 持久化模型

## 验收
- [ ] 播放后出现在最近
- [ ] 列表倒序
- [ ] 可一键 playNow/入队
- [ ] 测试写入、去重与列表
