# 实施：Web 歌词与真封面

## 依赖
- 后端路由已存在（`src/api/library.rs`：`song_artwork` / `artwork` / `song_lyrics`）。
- 前端：`CoverArt.tsx`（当前仅图标）、`PlayerBar.tsx`、`DetailDrawer.tsx`、`apps/web/src/api/library.ts`、`client.getBaseUrl`。
- 建议在 `web-playback-hardening` 后改 PlayerBar，避免控件回归；非硬阻塞。
- 在线词源非本任务。

## 步骤
1. 在 `library.ts` 增加 `songArtworkUrl(songId)`、`fetchSongLyrics(songId)`（类型对齐 OpenAPI）。
2. 改造 `CoverArt`：支持 `src`；img onError 降级图标；保留 spinning/mini。
3. `PlayerBar`：用 `snapshot.current_song.song_id` 生成 artwork URL 传入 CoverArt。
4. `DetailDrawer`：封面真图；歌词区保留/增强（必要时二次 fetch lyrics API）；加载与空态文案。
5. （可选）`TrackRow` 仅当列表 payload 已有 cover 或显式开启时再请求，默认可不改列表以免 N 图。
6. 测试：mock img error；有词/无词；PlayerBar 有 id 时 src 非空。
7. 手动：有嵌入封面曲、无封面曲、有 lyrics 曲各验一次。

## 主要文件
| 路径 | 动作 |
|---|---|
| `apps/web/src/features/player/CoverArt.tsx` | 真图 + 降级 |
| `apps/web/src/features/player/PlayerBar.tsx` | 传 src |
| `apps/web/src/features/player/PlayerBar.module.css` | img 样式 |
| `apps/web/src/components/DetailDrawer.tsx` (+ css) | 封面/词 |
| `apps/web/src/api/library.ts` | URL/fetch |
| `apps/web/src/features/player/player.helpers.test.ts` 或新测 | 单测 |
| `src/api/library.rs` | 只读参考（一般不改） |

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/features/player src/components
# 手动：有封面曲目播放条应出图；断 artwork 路径应回图标且不破版
```

## 风险
- 列表全量拉封面拖垮扫库机 → 默认仅播放条/详情。
- 回滚：CoverArt 可再只渲染图标，但不把「未接线」写成产品状态。

## 完成定义
- [ ] 有封面曲在播放条/详情显示图片
- [ ] 无封面或加载失败不破版，回退图标
- [ ] 有歌词可打开/在详情查看
- [ ] 测试覆盖降级与有词/无词
- [ ] 文档/代码无「永远只做装饰、不接 API」的敷衍表述
