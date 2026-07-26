# 实施：Smart playlist sync

## 步骤
1. 定位 smart 存储与 preview 实现，复用查询。
2. 实现 service `sync_smart(name)`。
3. 改 API/CLI 去掉 no-op。
4. 测 preview 与 sync 一致性。
5. 文档更新 help 文案。
6. `pnpm qa`。

## 文件
- `src/domain/playlist/**`
- `src/api/playlist.rs`
- `src/cli/playlist/**`
- 可选 web playlists UI
