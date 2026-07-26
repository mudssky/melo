# 在线歌词抓取与 LRC 结构化 — 设计

## 目标
本地无歌词时可选 provider 抓取；LRC 解析为时间轴。

## provider 接口
- trait `LyricsProvider`：`fetch(artist, title, duration) -> Option<LyricsResult>`
- 至少 1 个可关断实现（如 lrclib.net 公共 API；用户可关）
- 默认 **不联网**，需配置开启

## LRC 解析
- 解析 `[mm:ss.xx]` 行；支持偏移、双语（两行成对）
- 存储 schema：`song_lyrics` 增加 `timed_lines_json`（或新表）

## API
- `/api/library/songs/:id/lyrics` 返回 plain + timed
- 前端/TUI 按进度高亮

## 隐私
- provider 调用记录可关日志
- 用户可在 settings 关闭联网

## 非目标
- 付费源默认集成
- 强制联网
