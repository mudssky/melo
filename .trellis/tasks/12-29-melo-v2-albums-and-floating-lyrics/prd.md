# 专辑墙真封面与全宽专辑详情（已完成并验收）

## Goal

彻底替换早期占位的纯色方块专辑墙，让「专辑墙」成为真正可用且美观的专辑浏览与播放入口：
1. **后端真封面与详情能力**：升级 `/api/library/albums` 聚合返回 `artist`、`song_count`、`cover_song_id`、`latest_added_at`，并新增 `GET /api/library/albums/{id}` 返回专辑详情及按碟号/曲目号排序的完整曲目列表；
2. **前端真封面专辑墙**：优先加载音频真实内嵌封面图（`buildSongArtworkUrl`），仅无封面时平滑退回柔和渐变；支持搜索、多维排序（最近加入 / 专辑名 / 曲目数 / 年份）与卡片悬停快捷播放；
3. **全宽专辑详情页**：点击专辑卡片进入全宽详情页（大封面 + 专辑信息 + 一键播放 + 统一 `TrackTable` 粘性可排序虚拟滚动表格 + 后端排序记忆）。

## Checklist

- [x] 后端升级 `/api/library/albums` 并新增 `GET /api/library/albums/{id}`
- [x] 刷新 OpenAPI 与前端 `schema.d.ts`，补齐后端集成测试
- [x] 前端升级 `AlbumsView` 真封面墙、搜索排序、快捷播放与全宽专辑详情页（复用 `TrackTable`）
- [x] 跑通 `pnpm web:build && pnpm qa && cargo deny check` 并热更新 `ser8` 实测

## Verification Summary (2026-12-29)

- `pnpm web:build && pnpm qa && cargo deny check` 全绿。
- `ser8` 线上实测：1,579 张专辑全部聚合返回 `cover_song_id` / `artist` / `song_count` / `latest_added_at`，专辑封面接口实测 `HTTP 200 image/webp`，点击专辑可进入全宽 `TrackTable` 专辑详情页。
