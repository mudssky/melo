# Web 长曲目列表滚动条回弹与虚拟滚动/分页交互设计（规划讨论）

## 现象与根因诊断

用户实测反馈：在 Web 端曲库长列表里把滚动条拖到底部时，滚动条突然再次缩短并向上回弹。

排查 [LibraryView.tsx](file:///home/mudssky/projects/dev-workspace/apps/melo/apps/web/src/features/library/LibraryView.tsx) 与 [TrackTable.tsx](file:///home/mudssky/projects/dev-workspace/apps/melo/apps/web/src/features/library/TrackTable.tsx) 可见两处根因：

1. **无限续载 × 虚拟列表总高度漂移**：
   - `LibraryView` 使用 `useInfiniteQuery` 每次只拉取 `500` 首，而 `TrackTable` 把 `useVirtualizer({ count: songs.length })` 的虚拟总行数设为了**当前已加载条数**（如 `500`），而不是曲库真实总数 `total`（如 `7527`）。
   - 当用户把滚动条拖到 100% 底部时，触底事件 `onNearEnd` 触发拉取下一页 → `songs.length` 从 `500 → 1000 → 1500` → 容器虚拟高度瞬间翻倍，浏览器原生滚动条滑块立即缩短并**向上跳回 50% 位置**，手感非常割裂。
2. **数千首曲目下难以精确定位**：
   - 仅靠无限滚动缺少明确页码/位置坐标，用户想直达列表末尾、中间某段或迅速回到顶部/当前播放行都很费劲。

---

## 候选方案（待与用户讨论确认）

- **方案 A：PC 固定页码分页器 + 回到顶部/定位当前播放（推荐用于核对浏览型曲库表）**
  - 「全部歌曲 / 我喜欢的音乐」等大列表采用清晰的分页器（如每页 `100` / `200` 首可选，支持跳页、首末页、页码同步 URL 查询参数，移动端可保留滚动加载或精简上下页）；
  - 彻底消除滚动条回弹，同时保留「定位到当前播放曲目」与「回到顶部」按钮，点击任意一首播放仍按当前筛选与排序生成完整播放上下文。
- **方案 B：真·全量定高稀疏窗口虚拟滚动（True Total-Count Virtualizer）**
  - 虚拟列表首帧就按真实总数 `total` 锁定总高度（如 `7527 × 44px`），滚动条从头到尾比例恒定、**绝不回弹**；
  - 拖到任意位置（如第 5000 首）时按可见窗口 `offset/limit` 懒加载该页切片（未到达前显示轻骨架行），并配浮动「回到顶部」与「定位当前曲」按钮。
- **方案 C：混合方案**
  - 「全部歌曲 / 我喜欢的音乐」采用 **方案 A（页码分页）** 或 **方案 B（定高稀疏虚拟滚动）**，而「右侧播放列表抽屉（`PlaylistDrawer`）」与「专辑/歌单详情」因数据已全量在手，继续使用定高虚拟滚动并修复抽屉打开时不必要的重滚干扰。

## Checklist（讨论定稿后再实施）

- [ ] 与用户确认长列表交互路线（方案 A 页码分页 vs 方案 B 全量定高稀疏虚拟滚动 vs 方案 C 混合）
- [ ] 重构 `LibraryView` / `TrackTable`（及必要时 `PlaylistDrawer`）消除滚动条回弹，补齐「回到顶部 / 定位当前播放」快捷能力
- [ ] 跑通 `pnpm web:build && pnpm qa` 并热更新 `ser8` 实机验收
