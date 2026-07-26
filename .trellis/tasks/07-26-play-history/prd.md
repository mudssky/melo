# 最近播放与播放历史

## 状态
**planning · Wave2 · P2**

## 目标
记录用户听过的曲子，提供「最近播放」入口与简单历史列表，便于续听。

## In scope
- 存储：SQLite 表或等价（song_id、played_at、source）
- 写入时机：开始播或播完（design 定一种，推荐 **开始播防刷** 带去重窗口）
- API：list recent
- Web：最近播放页或库入口
- 上限与清理（如 500 条）

## Out of scope
- 听歌报告社交化
- 跨设备云同步

## 验收
- [ ] 播放后出现在最近
- [ ] 列表倒序
- [ ] 可一键 playNow/入队
- [ ] 测试写入与列表
