# 数据层收敛为单一 sqlx（SQLite + Repository Trait）与内嵌标签一等能力

## Goal

移除 rusqlite 与 sea-orm 双套并存，统一为 sqlx(SQLite WAL + FTS5) + sqlx::migrate!() + Repository Trait 隔离层（预留 postgres feature 扩展位），做实音频文件内嵌元数据/封面/LRC 歌词读写
