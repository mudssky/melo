# 专辑墙虚拟滚动性能优化与多展示视图切换

## Goal

解决专辑墙切换瞬间卡顿（连带阻塞全局歌词动画）的问题，并为专辑墙提供 4 种风格分明、可持久化的展示视图切换体验。

## 卡顿根因定位（已核实）

1. **全量 DOM 瞬间挂载（无虚拟滚动）**：`AlbumsView.tsx` 直接 `visibleAlbums.map(...)` 一次性挂载全部专辑卡片（千级专辑即 1~2 万 DOM），每次切进 Tab 同步触发全量 Layout / Paint，把共享主线程锁死，连带冻住 `requestAnimationFrame` 驱动的全局歌词动效与悬浮歌词。
2. **未缓存 `Intl.Collator` 的同步全量排序**：`AlbumsView.tsx` 每次重挂都在 `useMemo` 里对全量专辑逐次调用 `localeCompare(..., 'zh-Hans-CN')`，重复初始化 ICU 排序器开销巨大。
3. **同步切页与图片解码拥塞**：`App.tsx` 的 `navigateSection` 直接同步 `setSection`，未用 `startTransition` 让出动画帧；`<img>` 缺 `decoding="async"` 与离屏裁剪。
4. **视图单一且偏好未持久化**：目前只有一种 172px 卡片网格，且 `wallSort` 刷新即重置。

## 已拍板方案

1. **4 种展示视图（全部支持，默认 `grid` 标准封面墙）**：
   - `grid`（**默认 · 标准封面墙**）：规整 1:1 封面卡片 + 标题 / 艺人 / 年份 / 曲目数，兼容封面清晰度参差不齐的场景。
   - `poster`（**纯封面海报墙**）：高密度无边框纯封面拼贴，底部轻量渐变蒙层展示标题/快捷播放。
   - `list`（**详情列表**）：单行高密度表格（缩略封面 / 专辑名 / 艺人 / 年份 / 曲目数 / 快捷播放）。
   - `masonry`（**带曲目预览的错落瀑布流 · 4A**）：封面 + 专辑信息 + 前 3 首曲目名预览列表，由真实曲目数量形成自然高低差瀑布流，且每张卡片可直接点击预览曲目或整张播放。
2. **后端轻量化支持（供 4A 瀑布流零额外请求）**：
   - 扩展 `GET /api/library/albums` 返回 `preview_tracks: Vec<String>`（最多前 3 首曲目标题，单条聚合查询/窗口函数一次返回，避免 N+1 请求），同步刷新 OpenAPI 与前端 `schema.d.ts`。
3. **全视图虚拟滚动与主线程保护**：
   - 复用 `@tanstack/react-virtual` 为 4 种视图全部接入虚拟滚动（网格/海报/瀑布流结合 `ResizeObserver` 动态列数按行虚拟化，列表按行虚拟化，仅挂载可视区 + 少量 overscan）。
   - 使用模块级缓存的 `Intl.Collator('zh-Hans-CN')` 排序；`App.tsx` 切 Tab 使用 `startTransition`、`AlbumsView` 搜索使用 `useDeferredValue`；React Query 设置 `staleTime` 避免切回抖动。
   - 封面图补齐 `decoding="async"`、平滑淡入过渡与低饱和占位。
4. **视图模式与排序偏好持久化**：
   - 持久化记忆专辑墙当前视图模式（`grid | poster | list | masonry`）与排序方式（`recent | count | year | title`）。

## Acceptance Criteria

- [x] 扩展 `GET /api/library/albums` 返回 `preview_tracks`（最多 3 首曲目标题），无 N+1 查询，刷新 OpenAPI 与 `apps/web/src/api/schema.d.ts`
- [x] `AlbumsView` 实现 4 种展示视图（默认 `grid` 标准封面墙、`poster` 纯封面海报墙、`list` 详情列表、`masonry` 带曲目预览的错落瀑布流）并支持一键切换与持久化记忆
- [x] 全视图接入 `@tanstack/react-virtual` 虚拟滚动 + 缓存 `Intl.Collator` + `useDeferredValue` + `App.tsx` `startTransition` 切页，切换专辑墙不再阻塞全局歌词动画
- [x] 封面图支持 `loading="lazy"` + `decoding="async"` + 骨架平滑渐入占位，离屏不触发封面请求
- [x] 补齐 Rust 单测/集成测试与 Web 组件单测，通过 `pnpm qa`
