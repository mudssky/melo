//! 批量查询、SmartQuery 条件检索、分页排序、视图排序偏好与 FTS5 全文搜索。

use std::collections::HashMap;
use std::path::PathBuf;

use sqlx::{QueryBuilder, Row, Sqlite, SqliteConnection};

use super::{LibraryRepository, SongRecord, ViewPreferenceRecord, db_error};
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::core::model::player::QueueItem;
use crate::domain::library::query::{
    SortOrder, TrackSortBy, build_song_order_sql, build_song_search_sql,
};
use crate::domain::playlist::query::SmartQuery;

impl LibraryRepository {
    /// 按文件路径顺序返回对应歌曲 ID。按块查询避免超过 SQLite 参数上限。
    pub async fn song_ids_by_paths(&self, paths: &[PathBuf]) -> MeloResult<Vec<i64>> {
        let pool = connect(&self.settings).await?;
        let mut ids = HashMap::new();
        for chunk in paths.chunks(400) {
            let mut query =
                QueryBuilder::<Sqlite>::new("SELECT path, id FROM songs WHERE path IN (");
            let mut args = query.separated(",");
            for path in chunk {
                args.push_bind(path.to_string_lossy().into_owned());
            }
            query.push(")");
            ids.extend(
                query
                    .build_query_as::<(String, i64)>()
                    .fetch_all(&pool)
                    .await
                    .map_err(db_error)?,
            );
        }
        paths
            .iter()
            .map(|path| {
                let key = path.to_string_lossy();
                ids.get(key.as_ref())
                    .copied()
                    .ok_or_else(|| MeloError::Message(format!("未找到歌曲: {key}")))
            })
            .collect()
    }

    /// 分块查找队列数据。按原请求重组，保留顺序和重复歌曲。
    pub async fn queue_items_by_song_ids(&self, song_ids: &[i64]) -> MeloResult<Vec<QueueItem>> {
        let pool = connect(&self.settings).await?;
        let mut items = HashMap::new();
        for chunk in song_ids.chunks(400) {
            let mut query = QueryBuilder::<Sqlite>::new(
                "SELECT id, path, title, duration_seconds FROM songs WHERE id IN (",
            );
            let mut args = query.separated(",");
            for id in chunk {
                args.push_bind(*id);
            }
            query.push(")");
            for (song_id, path, title, duration_seconds) in query
                .build_query_as::<(i64, String, String, Option<f64>)>()
                .fetch_all(&pool)
                .await
                .map_err(db_error)?
            {
                items.insert(
                    song_id,
                    QueueItem {
                        song_id,
                        path,
                        title,
                        duration_seconds,
                    },
                );
            }
        }
        song_ids
            .iter()
            .map(|id| items.get(id).cloned().ok_or(MeloError::SongNotFound(*id)))
            .collect()
    }

    /// 批量读取指定歌曲集合的原始歌词与时间轴缓存（用于搜索结果构造歌词命中句段与时间戳）。
    ///
    /// # 参数
    /// - `song_ids`：目标歌曲 ID 切片
    ///
    /// # 返回值
    /// - `MeloResult<HashMap<i64, (Option<String>, Option<String>)>>`：`song_id -> (lyrics, timed_lines_json)`
    pub async fn load_lyrics_sources_for_songs(
        &self,
        song_ids: &[i64],
    ) -> MeloResult<HashMap<i64, (Option<String>, Option<String>)>> {
        if song_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let pool = connect(&self.settings).await?;
        let mut out = HashMap::with_capacity(song_ids.len());
        for chunk in song_ids.chunks(200) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "SELECT id, lyrics, timed_lines_json FROM songs WHERE lyrics IS NOT NULL AND id IN (",
            );
            let mut separated = qb.separated(", ");
            for &id in chunk {
                separated.push_bind(id);
            }
            separated.push_unseparated(")");
            let rows = qb.build().fetch_all(&pool).await.map_err(db_error)?;
            for row in rows {
                let id: i64 = row.try_get("id").map_err(db_error)?;
                let lyrics: Option<String> = row.try_get("lyrics").map_err(db_error)?;
                let timed: Option<String> = row.try_get("timed_lines_json").map_err(db_error)?;
                out.insert(id, (lyrics, timed));
            }
        }
        Ok(out)
    }

    /// 按 smart query 统计歌曲数量。
    pub async fn count_by_query(&self, query: &SmartQuery) -> MeloResult<usize> {
        let pool = connect(&self.settings).await?;
        Self::query_count(&mut *pool.acquire().await.map_err(db_error)?, query).await
    }

    /// 按 smart query 一次汇总歌曲数、累计总时长、最新入库时间与最多 4 个去重封面曲目 ID。
    ///
    /// # 参数
    /// - `query`：智能歌单查询条件
    ///
    /// # 返回值
    /// - `MeloResult<(usize, f64, Option<String>, Vec<i64>)>`：`(曲目数, 总时长秒, 最新 added_at, 代表封面 song_ids)`
    pub async fn summarize_by_query(
        &self,
        query: &SmartQuery,
    ) -> MeloResult<(usize, f64, Option<String>, Vec<i64>)> {
        let pool = connect(&self.settings).await?;
        let (source, params) = Self::query_source(query);
        // source 形如 " FROM songs LEFT JOIN ... WHERE ..."，将 artwork_refs JOIN 插入 WHERE 之前。
        let (from_part, where_part) = source
            .split_once(" WHERE ")
            .unwrap_or((source.as_str(), "1 = 1"));
        let sql = format!(
            "SELECT songs.id AS song_id, songs.duration_seconds, songs.added_at, songs.album_id,
                    ar.id AS artwork_id, ar.hash AS artwork_hash
             {from_part}
             LEFT JOIN artwork_refs ar ON ar.owner_kind = 'song' AND ar.owner_id = songs.id
             WHERE {where_part}
             ORDER BY songs.id ASC"
        );
        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        let rows = q.fetch_all(&pool).await.map_err(db_error)?;

        let mut total_duration = 0.0f64;
        let mut latest_added: Option<String> = None;
        let mut cover_ids: Vec<i64> = Vec::new();
        let mut seen_covers: std::collections::HashSet<String> = std::collections::HashSet::new();

        for row in &rows {
            if let Some(dur) = row
                .try_get::<Option<f64>, _>("duration_seconds")
                .map_err(db_error)?
                && dur.is_finite()
                && dur > 0.0
            {
                total_duration += dur;
            }
            let added_at: String = row.try_get("added_at").map_err(db_error)?;
            if !added_at.is_empty()
                && latest_added
                    .as_deref()
                    .is_none_or(|prev| added_at.as_str() > prev)
            {
                latest_added = Some(added_at);
            }
            if cover_ids.len() < 4 {
                let artwork_id: Option<i64> = row.try_get("artwork_id").map_err(db_error)?;
                if artwork_id.is_some() {
                    let song_id: i64 = row.try_get("song_id").map_err(db_error)?;
                    let artwork_hash: Option<String> =
                        row.try_get("artwork_hash").map_err(db_error)?;
                    let album_id: Option<i64> = row.try_get("album_id").map_err(db_error)?;
                    let key = artwork_hash
                        .filter(|h| !h.trim().is_empty())
                        .unwrap_or_else(|| match album_id {
                            Some(aid) => format!("album:{aid}"),
                            None => format!("song:{song_id}"),
                        });
                    if seen_covers.insert(key) {
                        cover_ids.push(song_id);
                    }
                }
            }
        }

        Ok((rows.len(), total_duration, latest_added, cover_ids))
    }

    fn query_source(query: &SmartQuery) -> (String, Vec<String>) {
        let (filter, params) = build_song_search_sql(query);
        (
            format!(
                " FROM songs LEFT JOIN artists ON artists.id = songs.artist_id
                  LEFT JOIN albums ON albums.id = songs.album_id WHERE {filter}"
            ),
            params,
        )
    }

    async fn query_count(conn: &mut SqliteConnection, query: &SmartQuery) -> MeloResult<usize> {
        let (source, params) = Self::query_source(query);
        let mut q =
            sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!("SELECT COUNT(*){source}")));
        for param in params {
            q = q.bind(param);
        }
        Ok(q.fetch_one(conn).await.map_err(db_error)? as usize)
    }

    /// 分页查询摘要；总数与当前页使用同一 SQLite 读快照，不取回歌词正文。
    ///
    /// # 参数
    /// - `query`：可选智能歌单过滤条件
    /// - `limit`、`offset`：页长及起始偏移
    ///
    /// # 返回值
    /// 当前页与总匹配数。
    pub async fn list_songs_page(
        &self,
        query: Option<&SmartQuery>,
        limit: u32,
        offset: u32,
    ) -> MeloResult<(Vec<SongRecord>, usize)> {
        self.list_songs_page_sorted(query, limit, offset, TrackSortBy::Default, SortOrder::Asc)
            .await
    }

    /// 带显式多维度排序的分页查询；总数与当前页使用同一 SQLite 读快照，不取回歌词正文。
    ///
    /// # 参数
    /// - `query`：可选智能歌单过滤条件
    /// - `limit`、`offset`：页长及起始偏移
    /// - `sort_by`：排序维度
    /// - `sort_order`：排序方向
    ///
    /// # 返回值
    /// - `MeloResult<(Vec<SongRecord>, usize)>`：当前页与总匹配数
    pub async fn list_songs_page_sorted(
        &self,
        query: Option<&SmartQuery>,
        limit: u32,
        offset: u32,
        sort_by: TrackSortBy,
        sort_order: SortOrder,
    ) -> MeloResult<(Vec<SongRecord>, usize)> {
        let pool = connect(&self.settings).await?;
        let mut tx = pool.begin().await.map_err(db_error)?;
        let all = SmartQuery::default();
        let query = query.unwrap_or(&all);
        let total = Self::query_count(&mut tx, query).await?;
        let (source, params) = Self::query_source(query);
        let order_sql = build_song_order_sql(sort_by, sort_order);
        let sql = format!(
            "SELECT songs.id, songs.title, NULL AS lyrics, songs.lyrics_source_kind,
              songs.duration_seconds, artists.name AS artist, albums.title AS album,
              songs.is_favorite, songs.rating,
              songs.added_at, songs.file_mtime, songs.relative_path{source} ORDER BY {order_sql} LIMIT ? OFFSET ?"
        );
        let mut q = sqlx::query_as(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        let page = q
            .bind(i64::from(limit.clamp(1, 500)))
            .bind(i64::from(offset))
            .fetch_all(&mut *tx)
            .await
            .map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok((page, total))
    }

    /// 列出所有已保存的视图排序偏好（跨浏览器/客户端同步）。
    pub async fn list_view_preferences(&self) -> MeloResult<Vec<ViewPreferenceRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT view_key, sort_by, sort_order, updated_at
             FROM view_preferences
             ORDER BY view_key ASC",
        )
        .fetch_all(&pool)
        .await
        .map_err(db_error)?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let view_key: String = row.try_get("view_key").map_err(db_error)?;
            let sort_by_raw: String = row.try_get("sort_by").map_err(db_error)?;
            let sort_order_raw: String = row.try_get("sort_order").map_err(db_error)?;
            let updated_at: String = row.try_get("updated_at").map_err(db_error)?;
            out.push(ViewPreferenceRecord {
                view_key,
                sort_by: TrackSortBy::parse_str(&sort_by_raw).unwrap_or_default(),
                sort_order: SortOrder::parse_str(&sort_order_raw).unwrap_or(SortOrder::Desc),
                updated_at,
            });
        }
        Ok(out)
    }

    /// 保存或更新指定视图的排序偏好（纯 SQLite 持久化，不受 `library.read_only` 限制）。
    ///
    /// # 参数
    /// - `view_key`：视图标识（如 `library`、`favorites`、`folders`、`playlist:VocaloidCN`）
    /// - `sort_by`：排序维度
    /// - `sort_order`：排序方向
    ///
    /// # 返回值
    /// - `MeloResult<ViewPreferenceRecord>`：保存后的偏好记录
    pub async fn upsert_view_preference(
        &self,
        view_key: &str,
        sort_by: TrackSortBy,
        sort_order: SortOrder,
    ) -> MeloResult<ViewPreferenceRecord> {
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO view_preferences (view_key, sort_by, sort_order, updated_at)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(view_key) DO UPDATE SET
                 sort_by = excluded.sort_by,
                 sort_order = excluded.sort_order,
                 updated_at = excluded.updated_at",
        )
        .bind(view_key)
        .bind(sort_by.as_str())
        .bind(sort_order.as_str())
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(db_error)?;

        Ok(ViewPreferenceRecord {
            view_key: view_key.to_string(),
            sort_by,
            sort_order,
            updated_at: now,
        })
    }

    /// 列出智能歌单的歌曲，不限页长。
    pub async fn list_by_query(&self, query: &SmartQuery) -> MeloResult<Vec<SongRecord>> {
        let pool = connect(&self.settings).await?;
        let (source, params) = Self::query_source(query);
        let sql = format!(
            "SELECT songs.id, songs.title, songs.lyrics, songs.lyrics_source_kind,
              songs.duration_seconds, artists.name AS artist, albums.title AS album,
              songs.is_favorite, songs.rating,
              songs.added_at, songs.file_mtime, songs.relative_path{source} ORDER BY songs.id"
        );
        let mut q = sqlx::query_as(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        q.fetch_all(&pool).await.map_err(db_error)
    }

    /// 直接取智能歌单的队列字段，避免按歌曲逐项回查。
    pub(crate) async fn queue_for_query(&self, query: &SmartQuery) -> MeloResult<Vec<QueueItem>> {
        let pool = connect(&self.settings).await?;
        let (source, params) = Self::query_source(query);
        let sql = format!(
            "SELECT songs.id, songs.path, songs.title, songs.duration_seconds{source} ORDER BY songs.id"
        );
        let mut q =
            sqlx::query_as::<_, (i64, String, String, Option<f64>)>(sqlx::AssertSqlSafe(sql));
        for param in params {
            q = q.bind(param);
        }
        Ok(q.fetch_all(&pool)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|(song_id, path, title, duration_seconds)| QueueItem {
                song_id,
                path,
                title,
                duration_seconds,
            })
            .collect())
    }

    /// 利用 SQLite FTS5 进行快速全文检索（供 v2 高性能搜索入口调用）。
    ///
    /// # 参数
    /// - `term`：全文检索词
    /// - `limit`：返回条数上限
    ///
    /// # 返回值
    /// - `MeloResult<Vec<SongRecord>>`：命中的歌曲摘要列表
    pub async fn search_fts(&self, term: &str, limit: usize) -> MeloResult<Vec<SongRecord>> {
        let term = term.trim();
        if term.is_empty() {
            return Ok(Vec::new());
        }
        let pool = connect(&self.settings).await?;
        if term.chars().count() < 3 {
            // 转义 SQL LIKE 通配符，防止用户输入 `%` / `_` 触发全表匹配
            let escaped_like = term
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let pattern = format!("%{escaped_like}%");
            return sqlx::query_as(
                "SELECT s.id, s.title, s.lyrics, s.lyrics_source_kind,
                s.duration_seconds, a.name AS artist, al.title AS album,
                s.is_favorite, s.rating, s.added_at, s.file_mtime, s.relative_path
                FROM songs s
                LEFT JOIN artists a ON s.artist_id=a.id
                LEFT JOIN albums al ON s.album_id=al.id
                WHERE s.title LIKE ? ESCAPE '\\' OR s.lyrics LIKE ? ESCAPE '\\' OR s.genre LIKE ? ESCAPE '\\' ORDER BY s.id LIMIT ?",
            )
            .bind(&pattern)
            .bind(&pattern)
            .bind(&pattern)
            .bind(limit.clamp(1, 500) as i64)
            .fetch_all(&pool)
            .await
            .map_err(db_error);
        }
        // 用双引号转义 FTS5 特殊字符，避免用户输入连字符/冒号触发语法错误。
        let escaped = format!("\"{}\"", term.replace('"', "\"\""));
        sqlx::query_as::<_, SongRecord>(
            "SELECT s.id, s.title, s.lyrics, s.lyrics_source_kind,
                    s.duration_seconds, a.name AS artist, al.title AS album,
                    s.is_favorite, s.rating,
                    s.added_at, s.file_mtime, s.relative_path
             FROM songs_fts f
             JOIN songs s ON s.id = f.rowid
             LEFT JOIN artists a ON a.id = s.artist_id
             LEFT JOIN albums al ON al.id = s.album_id
             WHERE songs_fts MATCH ?
             ORDER BY bm25(songs_fts), s.id ASC
             LIMIT ?",
        )
        .bind(escaped)
        .bind(limit.clamp(1, 500) as i64)
        .fetch_all(&pool)
        .await
        .map_err(db_error)
    }
}
