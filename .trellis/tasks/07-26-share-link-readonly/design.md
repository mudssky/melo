# 设计：只读分享

## Token
随机高熵；DB 表存 hash、exp、scope。

## 入口
`/share/:id` 只读播放器子集；仍走 stream 鉴权用 share token。
