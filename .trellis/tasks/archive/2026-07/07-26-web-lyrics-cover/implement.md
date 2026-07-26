# 实施：Web 歌词与真封面

## 依赖
- 后端路由已存在；不改出声语义。

## 步骤
1. [x] `songArtworkUrl` / `fetchSongLyrics` + 类型
2. [x] `CoverArt`：src + onError 降级
3. [x] `PlayerBar` 传 artwork URL
4. [x] `DetailDrawer` 真封面 + detail/lyrics API 优先级
5. [x] 测试：img error、有词/无词、API 补词
6. [ ] 手动有封面曲（可选）

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/features/player/coverLyrics.test.tsx
# 7 passed；helpers 45 仍绿
```

## 完成定义
- [x] 有 id 时 CoverArt/PlayerBar 使用 artwork URL
- [x] 失败降级图标不破版
- [x] 有歌词可查看；无词空态
- [x] 测试覆盖
