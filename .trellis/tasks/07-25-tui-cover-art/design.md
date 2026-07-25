# TUI 封面艺术显示 — 设计

## 目标
TUI 显示当前/选中曲封面（终端能力内）。

## 渲染
- sixel / kitty 图形协议（终端支持时）；不支持降级为色块 ASCII
- 消费 `cover-blob-storage` 的缩略图 API
- 缓存在 TUI 进程内，避免重复拉

## 性能
- 异步加载，不阻塞按键
- 失败优雅降级（占位框）

## 依赖
- soft：cover-blob-storage（无之则只能用外部路径）

## 非目标
- 高保真图形协议全集
