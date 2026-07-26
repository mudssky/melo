# 设计：播放历史

## 写入
- PlayerService 在 current 切换且真正进入 playing 时记录
- 同一 song_id N 分钟内去重更新时间戳

## 读取
- `GET /api/library/recent?limit=`
- 不进 queue 持久化通道，独立表

## 隐私
仅本地 DB；无遥测。
