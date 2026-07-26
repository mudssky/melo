# WebUI 歌单与队列 — 设计

## SoT
父级 design-system（QueueSheet、TrackRow、危险操作）。

## 页面
- `/playlists` 列表 + `/playlists/:id` 详情
- 队列：PlayerBar 展开的 `QueueSheet`（也可独立 `/queue` 页）

## 歌单组件
- `PlaylistList`：static/smart/ephemeral 用 chip 标记
- `PlaylistForm`：创建/重命名（modal）
- `SongPicker`：从库多选加入
- 删除/移除：`ConfirmationDialog`，危险按钮单独区
- Load：`load --replace | --append --play` → 对应 API

## 队列组件
- `QueueSheet`：当前曲高亮（accent 竖条 + 字重 600）
- 行：拖拽 reorder（@dnd-kit/core）｜删除｜play index
- 顶部：清空（危险确认）

## 数据
- playlist：`/api/playlists/*`
- queue：`/api/queue` show/remove/move/clear/play

## a11y
- 拖拽有键盘替代（上移/下移按钮）
- chip 颜色 + 文字

## 非目标
- smart playlist DSL 可视化编辑（后置）
