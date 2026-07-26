# 设计：Web 歌词与封面

## 封面
- URL：已有 library artwork 路由
- `<img>` onError → 占位图标
- PlayerBar 与 DetailDrawer 共用 CoverArt

## 歌词
- 拉 `/lyrics`；LRC 若已结构化则按行；否则纯文本
- 不阻塞播放

## 性能
- 封面缩略优先（若 API 支持 thumb）；否则原图 + CSS contain
