# 封面原始 BLOB 存储 — 设计

## 目标
封面不仅存路径，可存字节 + 缩略图，TUI/Web 稳定取图。

## 策略
- 文件缓存目录 `<data>/covers/<sha1>.{jpg,png}`，DB 存相对引用（`artwork_refs.cache_path` / `hash`）
- 派生缩略图：`<sha1>_thumb.webp`（按需生成，最长边 256）
- 上限：`library.covers.max_bytes`（默认 512 MiB）；超限时按文件 mtime 做 LRU 清理
- 配置可选 `library.covers.path` 覆盖缓存目录
## API
- `GET /api/library/songs/:id/artwork?size=thumb|full`
- 无图返回占位或 404

## 清理
- doctor 增加 covers 统计
- `melo db vacuum` 可选清理孤儿

## 非目标
- 云对象存储多后端
