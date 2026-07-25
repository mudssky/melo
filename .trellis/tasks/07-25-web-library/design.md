# WebUI 媒体库浏览与搜索 — 设计

## SoT
父级 `design-system.md`（布局、TrackRow、虚拟列表）。

## 路由
- `/library/songs` `/library/artists` `/library/albums`
- `/library/search?q=...`
- 顶部 Tab 切 Songs/Artists/Albums

## 组件
- `TrackRow`：封面缩略（lazy + aspect-ratio 防 CLS）｜标题｜艺术家｜时长（tabular-nums）｜行操作（加入队列 / 详情）
- `VirtualList`：>50 行虚拟滚动（react-window 或 @tanstack/react-virtual）
- `SearchField`：debounce 300ms；最近 query 存 localStorage
- `EmptyState`：无库 → 提示 `melo library scan`
- `DetailDrawer`：点单曲打开右侧抽屉（元数据/歌词只读）

## 数据
- `useSongs(limit, offset)` → `/api/library/songs`
- `useStats()` → `/api/library/stats`
- `useSearch(q)` → `/api/library/search`
- 加入队列：`POST /api/queue/add`

## 状态/加载
- skeleton 行（animate-pulse）
- 错误 toast + 重试
- 路由切换保留 scroll（react-router 的 `useSearchParams` + 滚动容器 ref）

## a11y
- 列表用 `<ul>` + `<li role="row">`
- 行 Enter 可加入队列
- 搜索 input 有 label + 提示

## 非目标
- 编辑元数据
- organize UI
