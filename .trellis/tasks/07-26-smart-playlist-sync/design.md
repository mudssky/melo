# 设计：Smart playlist sync

## 现状
- `src/api/playlist.rs` / CLI 明示 phase1 no-op
- smart 定义应已在配置或表字段（实施时核对 repository）

## 算法（逻辑）
1. 加载 smart 定义（query/规则）
2. 查询 library 得 song_id 集
3. diff 现有 members → add/remove
4. 事务写入
5. publish PlaylistEvent
6. 返回 `{ added, removed, total }`

## 并发
sync 中禁止无保护交错 delete playlist；行级/playlist 锁或单 flight。

## Web
歌单详情「同步」按钮调用同一 API。
