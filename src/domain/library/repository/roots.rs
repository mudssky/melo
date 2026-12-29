use super::{LibraryRepository, LibraryRootRecord, RootScanStatsUpdate, SongFingerprint, db_error};
use crate::core::config::settings::LibraryRootConfig;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use sqlx::Row;
use std::collections::HashMap;
use std::path::Path;

impl LibraryRepository {
    /// 规范化曲库根目录路径字符串（去除尾部斜杠，保留 POSIX 根 `/`）。
    ///
    /// # 参数
    /// - `raw`：原始目录路径
    ///
    /// # 返回值
    /// - `String`：规范化路径
    pub fn normalize_root_path(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed == "/" {
            return "/".to_string();
        }
        let stripped = trimmed.trim_end_matches(['/', '\\']);
        if stripped.is_empty() {
            trimmed.to_string()
        } else {
            stripped.to_string()
        }
    }

    /// 构造用于精确匹配某根目录及其子路径的 SQL LIKE 模式（转义 `%`、`_`、`\`）。
    fn root_like_patterns(normalized_root: &str) -> (String, String) {
        let escaped = normalized_root
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        if normalized_root == "/" {
            ("/%".to_string(), "/%".to_string())
        } else {
            (format!("{escaped}/%"), format!("{escaped}\\\\%"))
        }
    }

    /// 将单行 `library_roots` 转换为领域记录。按目录组件匹配，SQLite LIKE
    /// 的 ASCII 大小写折叠不适用于 Linux 目录归属。
    fn hydrate_library_root(row: sqlx::sqlite::SqliteRow) -> MeloResult<LibraryRootRecord> {
        let path: String = row.try_get("path").map_err(db_error)?;
        let song_count = row.try_get::<i64, _>("song_count").map_err(db_error)? as u64;
        let read_only: i64 = row
            .try_get("read_only")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let enabled: i64 = row
            .try_get("enabled")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let from_config: i64 = row
            .try_get("from_config")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_added: i64 = row
            .try_get("last_scan_added")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_updated: i64 = row
            .try_get("last_scan_updated")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_skipped: i64 = row
            .try_get("last_scan_skipped")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_pruned: i64 = row
            .try_get("last_scan_pruned")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let last_scan_errors: i64 = row
            .try_get("last_scan_errors")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(LibraryRootRecord {
            id: row
                .try_get("id")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            path,
            name: row
                .try_get("name")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            read_only: read_only != 0,
            enabled: enabled != 0,
            from_config: from_config != 0,
            song_count,
            last_scanned_at: row
                .try_get("last_scanned_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            last_scan_duration_ms: row
                .try_get("last_scan_duration_ms")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            last_scan_added: u64::try_from(last_scan_added).unwrap_or(0),
            last_scan_updated: u64::try_from(last_scan_updated).unwrap_or(0),
            last_scan_skipped: u64::try_from(last_scan_skipped).unwrap_or(0),
            last_scan_pruned: u64::try_from(last_scan_pruned).unwrap_or(0),
            last_scan_errors: u64::try_from(last_scan_errors).unwrap_or(0),
            last_scan_error_summary: row
                .try_get("last_scan_error_summary")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            created_at: row
                .try_get("created_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            updated_at: row
                .try_get("updated_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
        })
    }

    /// 列出全部已注册的曲库根目录。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<LibraryRootRecord>>`：根目录列表（含曲目数与最近扫描统计）
    pub async fn list_library_roots(&self) -> MeloResult<Vec<LibraryRootRecord>> {
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT id, path, name, read_only, enabled, from_config,
                    (SELECT COUNT(*) FROM songs s WHERE s.path = library_roots.path
                      OR substr(s.path, 1, length(rtrim(library_roots.path, '/'))+1) = rtrim(library_roots.path, '/') || '/'
                      OR (? AND substr(s.path, 1, length(library_roots.path)+1) = library_roots.path || char(92))) AS song_count,
                    last_scanned_at, last_scan_duration_ms,
                    last_scan_added, last_scan_updated, last_scan_skipped,
                    last_scan_pruned, last_scan_errors, last_scan_error_summary,
                    created_at, updated_at
             FROM library_roots
             ORDER BY id ASC",
        )
        .bind(cfg!(windows))
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            items.push(Self::hydrate_library_root(row)?);
        }
        Ok(items)
    }

    /// 按 ID 获取单个曲库根目录。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    ///
    /// # 返回值
    /// - `MeloResult<Option<LibraryRootRecord>>`：命中记录或 `None`
    pub async fn get_library_root(&self, id: i64) -> MeloResult<Option<LibraryRootRecord>> {
        let pool = connect(&self.settings).await?;
        let row = sqlx::query(
            "SELECT id, path, name, read_only, enabled, from_config,
                    (SELECT COUNT(*) FROM songs s WHERE s.path = library_roots.path
                      OR substr(s.path, 1, length(rtrim(library_roots.path, '/'))+1) = rtrim(library_roots.path, '/') || '/'
                      OR (? AND substr(s.path, 1, length(library_roots.path)+1) = library_roots.path || char(92))) AS song_count,
                    last_scanned_at, last_scan_duration_ms,
                    last_scan_added, last_scan_updated, last_scan_skipped,
                    last_scan_pruned, last_scan_errors, last_scan_error_summary,
                    created_at, updated_at
             FROM library_roots
             WHERE id = ?
             LIMIT 1",
        )
        .bind(cfg!(windows))
        .bind(id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        match row {
            Some(row) => Ok(Some(Self::hydrate_library_root(row)?)),
            None => Ok(None),
        }
    }

    /// 仅首次登记扫描目录，已存在的名称和保护策略不受影响。
    pub async fn register_library_root_if_absent(&self, path: &str) -> MeloResult<()> {
        let normalized = Self::normalize_root_path(path);
        if normalized.is_empty() {
            return Err(MeloError::Message("library_root_path_empty".into()));
        }
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "INSERT INTO library_roots (path, created_at, updated_at)
             VALUES (?, ?, ?) ON CONFLICT(path) DO NOTHING",
        )
        .bind(normalized)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(db_error)?;
        Ok(())
    }

    /// 新增或更新曲库根目录（按规范化路径幂等去重）。
    ///
    /// # 参数
    /// - `path`：目录路径
    /// - `name`：可选展示名称
    /// - `read_only`：是否启用只读保护
    /// - `enabled`：是否参与全库扫描
    /// - `from_config`：是否由配置文件同步
    ///
    /// # 返回值
    /// - `MeloResult<LibraryRootRecord>`：持久化后的根目录记录
    pub async fn upsert_library_root(
        &self,
        path: &str,
        name: Option<&str>,
        read_only: bool,
        enabled: bool,
        from_config: bool,
    ) -> MeloResult<LibraryRootRecord> {
        let normalized = Self::normalize_root_path(path);
        if normalized.is_empty() {
            return Err(MeloError::Message("library_root_path_empty".to_string()));
        }
        let clean_name = name
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();

        // POST 重复登记和配置同步只允许收紧权限；解除只读必须使用显式 PATCH。
        let id=sqlx::query_scalar::<_,i64>(
            "INSERT INTO library_roots
             (path,name,read_only,enabled,from_config,created_at,updated_at)
             VALUES (?,?,?,?,?,?,?)
             ON CONFLICT(path) DO UPDATE SET
                from_config = max(library_roots.from_config,excluded.from_config),
                name = CASE WHEN excluded.from_config THEN COALESCE(library_roots.name,excluded.name)
                       ELSE COALESCE(excluded.name,library_roots.name) END,
                read_only = max(library_roots.read_only,excluded.read_only),
                enabled = CASE WHEN excluded.from_config THEN library_roots.enabled ELSE excluded.enabled END,
                updated_at=excluded.updated_at
             RETURNING id"
        ).bind(normalized).bind(clean_name).bind(read_only).bind(enabled).bind(from_config)
         .bind(&now).bind(&now).fetch_one(&pool).await.map_err(db_error)?;

        self.get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))
    }

    /// 更新指定曲库根目录的名称、只读或启用状态。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    /// - `name`：可选更新名称（`Some(None)` 清空名称）
    /// - `read_only`：可选更新只读开关
    /// - `enabled`：可选更新启用开关
    ///
    /// # 返回值
    /// - `MeloResult<LibraryRootRecord>`：更新后的记录
    pub async fn update_library_root(
        &self,
        id: i64,
        name: Option<Option<&str>>,
        read_only: Option<bool>,
        enabled: Option<bool>,
    ) -> MeloResult<LibraryRootRecord> {
        // 只更新显式字段，避免并发改名把旧的权限快照写回去。
        let pool = connect(&self.settings).await?;
        let result = sqlx::query(
            "UPDATE library_roots SET
               name = CASE WHEN ? THEN ? ELSE name END,
               read_only = COALESCE(?, read_only), enabled = COALESCE(?, enabled),
               updated_at = ? WHERE id = ?",
        )
        .bind(name.is_some())
        .bind(name.flatten().map(str::trim).filter(|s| !s.is_empty()))
        .bind(read_only)
        .bind(enabled)
        .bind(crate::core::db::now_text())
        .bind(id)
        .execute(&pool)
        .await
        .map_err(db_error)?;
        if result.rows_affected() == 0 {
            return Err(MeloError::Message(format!("library_root_not_found:{id}")));
        }

        self.get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))
    }

    /// 删除已注册的曲库根目录，可选同步清理其下已索引歌曲（绝不删除磁盘原文件）。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    /// - `prune_songs`：为 `true` 时从数据库移除该目录下的歌曲索引
    ///
    /// # 返回值
    /// - `MeloResult<u64>`：被移除的歌曲索引数
    pub async fn delete_library_root(&self, id: i64, prune_songs: bool) -> MeloResult<u64> {
        let Some(root) = self.get_library_root(id).await? else {
            return Err(MeloError::Message(format!("library_root_not_found:{id}")));
        };
        let mut pruned = 0u64;
        if prune_songs {
            let fingerprints = self
                .list_song_fingerprints_under_root(Path::new(&root.path))
                .await?;
            let ids: Vec<i64> = fingerprints.values().map(|fp| fp.song_id).collect();
            pruned = self.delete_songs_by_ids(&ids).await?;
        }
        let pool = connect(&self.settings).await?;
        sqlx::query("DELETE FROM library_roots WHERE id = ?")
            .bind(id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(pruned)
    }

    /// 将 `config.toml` 中声明的 `[[library.roots]]` 幂等合并同步进数据库。
    ///
    /// # 参数
    /// - `roots`：配置声明的根目录列表
    ///
    /// # 返回值
    /// - `MeloResult<()>`：同步结果
    pub async fn sync_config_library_roots(&self, roots: &[LibraryRootConfig]) -> MeloResult<()> {
        for item in roots {
            let trimmed = item.path.trim();
            if trimmed.is_empty() {
                continue;
            }
            self.upsert_library_root(trimmed, item.name.as_deref(), item.read_only, true, true)
                .await?;
        }
        Ok(())
    }

    /// 回写指定根目录的最近扫描统计（若该路径在 `library_roots` 中已注册）。
    ///
    /// # 参数
    /// - `root_path`：目录路径
    /// - `stats`：本次扫描结果统计
    ///
    /// # 返回值
    /// - `MeloResult<()>`：写入结果
    pub async fn record_root_scan_result(
        &self,
        root_path: &str,
        stats: &RootScanStatsUpdate,
    ) -> MeloResult<()> {
        let normalized = Self::normalize_root_path(root_path);
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        sqlx::query(
            "UPDATE library_roots
             SET last_scanned_at = ?,
                 last_scan_duration_ms = ?,
                 last_scan_added = ?,
                 last_scan_updated = ?,
                 last_scan_skipped = ?,
                 last_scan_pruned = ?,
                 last_scan_errors = ?,
                 last_scan_error_summary = ?,
                 updated_at = ?
             WHERE path = ?",
        )
        .bind(&now)
        .bind(stats.duration_ms)
        .bind(i64::try_from(stats.added).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.updated).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.skipped).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.pruned).unwrap_or(i64::MAX))
        .bind(i64::try_from(stats.errors).unwrap_or(i64::MAX))
        .bind(&stats.error_summary)
        .bind(&now)
        .bind(&normalized)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        Ok(())
    }

    /// 检查给定音频路径是否命中任何开启 `read_only = 1` 的曲库根目录。
    ///
    /// # 参数
    /// - `path`：目标音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：命中只读根目录时返回 `true`
    pub async fn is_path_under_read_only_root(&self, path: &Path) -> MeloResult<bool> {
        let pool = connect(&self.settings).await?;
        let mut roots =
            sqlx::query_scalar::<_, String>("SELECT path FROM library_roots WHERE read_only != 0")
                .fetch_all(&pool)
                .await
                .map_err(db_error)?;
        roots.extend(
            self.settings
                .library
                .roots
                .iter()
                .filter(|r| r.read_only && !r.path.trim().is_empty())
                .map(|r| r.path.trim().to_owned()),
        );
        if roots.is_empty() {
            return Ok(false);
        }
        let absolute = std::path::absolute(path).map_err(|_| MeloError::LibraryReadOnly)?;
        tokio::task::spawn_blocking(move || {
            // 对尚未创建的目标，解析最近的真实祖先并补回缺失后缀。
            let mut ancestor = absolute.as_path();
            while !ancestor
                .try_exists()
                .map_err(|_| MeloError::LibraryReadOnly)?
            {
                ancestor = ancestor.parent().ok_or(MeloError::LibraryReadOnly)?;
            }
            let resolved = ancestor
                .canonicalize()
                .map_err(|_| MeloError::LibraryReadOnly)?
                .join(
                    absolute
                        .strip_prefix(ancestor)
                        .map_err(|_| MeloError::LibraryReadOnly)?,
                );
            for root in roots {
                let raw = std::path::absolute(root).map_err(|_| MeloError::LibraryReadOnly)?;
                if absolute.starts_with(&raw)
                    || resolved.starts_with(&raw)
                    || raw
                        .canonicalize()
                        .is_ok_and(|canonical| resolved.starts_with(canonical))
                {
                    return Ok(true);
                }
            }
            Ok(false)
        })
        .await
        .map_err(|e| MeloError::Message(e.to_string()))?
    }

    /// 一次性查询指定根目录下全部已索引歌曲的文件指纹，用于增量扫描快速比对。
    ///
    /// # 参数
    /// - `root_path`：待扫描根目录
    ///
    /// # 返回值
    /// - `MeloResult<HashMap<String, SongFingerprint>>`：路径到指纹的映射表
    pub async fn list_song_fingerprints_under_root(
        &self,
        root_path: &Path,
    ) -> MeloResult<HashMap<String, SongFingerprint>> {
        let normalized = Self::normalize_root_path(&root_path.to_string_lossy());
        let (slash_pat, backslash_pat) = Self::root_like_patterns(&normalized);
        let pool = connect(&self.settings).await?;
        let rows = sqlx::query(
            "SELECT id, path, file_size, file_mtime, scan_fingerprint
             FROM songs
             WHERE path = ?
                OR path LIKE ? ESCAPE '\\'
                OR path LIKE ? ESCAPE '\\'",
        )
        .bind(&normalized)
        .bind(slash_pat)
        .bind(backslash_pat)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut map = HashMap::with_capacity(rows.len());
        for row in rows {
            let path: String = row
                .try_get("path")
                .map_err(|err| MeloError::Message(err.to_string()))?;
            let fp = SongFingerprint {
                song_id: row
                    .try_get("id")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                file_size: row
                    .try_get("file_size")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
                scan_fingerprint: row.try_get("scan_fingerprint").map_err(db_error)?,
                file_mtime: row
                    .try_get("file_mtime")
                    .map_err(|err| MeloError::Message(err.to_string()))?,
            };
            // SQL LIKE 只选出候选集：大小写不同或 Linux 上含反斜杠的目录不得参与误删。
            if Path::new(&path).starts_with(Path::new(&normalized)) {
                map.insert(path, fp);
            }
        }
        Ok(map)
    }
}
