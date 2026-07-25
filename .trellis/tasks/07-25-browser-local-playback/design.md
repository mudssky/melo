# 浏览器本地播放输出 — 设计

## 目标
设计 §2 的 browser 输出：浏览器解码出声，daemon 可不播。

## 资源传输
- 新 API：`GET /api/library/songs/:id/stream` 返回 audio/mpeg 等
- 支持 HTTP Range（seek / 缓冲）
- 鉴权：一期局域网；正式需 token（与 Web 鉴权方案一致）

## 前端
- HTMLAudioElement 由 PlayerBar 持有（`mode='local'`）
- 与 remote 共享：state/mode/seek API；只换 backend
- queue 仍以 daemon 为权威，前端订阅

## 安全
- 路径穿越校验：song_id → DB path，禁止 `..`
- CORS：仅同源或显式允许
- 大文件：支持 Range，避免全量入内存

## 非目标
- DRM
- 替代 library 权威
