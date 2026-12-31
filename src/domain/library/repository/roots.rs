use super::{LibraryRepository, LibraryRootRecord, RootScanStatsUpdate, SongFingerprint, db_error};
use crate::core::config::settings::LibraryRootConfig;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::path::Path;

/// 跨平台路径前缀类型，用于在任意宿主机上一致解析 POSIX 与 Windows 路径。
#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedPathPrefix {
    /// Windows 盘符前缀（统一标准化为 ASCII 大写字母，如 `D`）。
    WindowsDrive(char),
    /// Windows UNC 共享前缀（`\\server\share`，服务器与共享名大小写不敏感）。
    WindowsUnc(String, String),
    /// POSIX 绝对路径（以 `/` 开头）。
    PosixAbsolute,
    /// 相对路径。
    Relative,
}

impl ParsedPathPrefix {
    fn is_windows_style(&self) -> bool {
        matches!(self, Self::WindowsDrive(_) | Self::WindowsUnc(_, _))
    }
}

/// 解析跨平台路径字符串为「前缀类型 + 规范化路径段」；若包含 `..` 或空字符串则返回 `None`。
fn parse_cross_os_path(raw: &str) -> Option<(ParsedPathPrefix, Vec<&str>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let bytes = trimmed.as_bytes();
    let (prefix, rest) = if bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes.len() == 2 || bytes[2] == b'/' || bytes[2] == b'\\')
    {
        (
            ParsedPathPrefix::WindowsDrive((bytes[0] as char).to_ascii_uppercase()),
            &trimmed[2..],
        )
    } else if let Some(after_unc) = trimmed.strip_prefix("\\\\") {
        let mut iter = after_unc.split(['/', '\\']).filter(|seg| !seg.is_empty());
        let server = iter.next()?;
        let share = iter.next()?;
        if server == "." || server == ".." || share == "." || share == ".." {
            return None;
        }
        let mut segs = Vec::new();
        for seg in iter {
            match seg {
                "." => {}
                ".." => return None,
                other => segs.push(other),
            }
        }
        return Some((
            ParsedPathPrefix::WindowsUnc(server.to_ascii_lowercase(), share.to_ascii_lowercase()),
            segs,
        ));
    } else if let Some(after_slash) = trimmed.strip_prefix('/') {
        (ParsedPathPrefix::PosixAbsolute, after_slash)
    } else {
        (ParsedPathPrefix::Relative, trimmed)
    };

    let mut segs = Vec::new();
    for seg in rest.split(['/', '\\']).filter(|seg| !seg.is_empty()) {
        match seg {
            "." => {}
            ".." => return None,
            other => segs.push(other),
        }
    }
    Some((prefix, segs))
}

fn is_windows_style_path(raw: &str) -> bool {
    parse_cross_os_path(raw)
        .map(|(prefix, _)| prefix.is_windows_style())
        .unwrap_or(false)
}

fn escape_like_literal(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

impl LibraryRepository {
    /// 规范化曲库根目录路径字符串（去除尾部斜杠；保留 POSIX 根 `/` 与 Windows 盘符根如 `D:\`，
    /// 并将 Windows 盘符/UNC 路径统一为 `\` 分隔符）。
    ///
    /// # 参数
    /// - `raw`：原始目录路径
    ///
    /// # 返回值
    /// - `String`：规范化路径
    pub fn normalize_root_path(raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        if trimmed == "/" {
            return "/".to_string();
        }
        if is_windows_style_path(trimmed) {
            let unified = trimmed.replace('/', "\\");
            let stripped = unified.trim_end_matches('\\');
            let bytes = stripped.as_bytes();
            if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                return format!("{stripped}\\");
            }
            return if stripped.is_empty() {
                unified
            } else {
                stripped.to_string()
            };
        }
        let stripped = trimmed.trim_end_matches(['/', '\\']);
        if stripped.is_empty() {
            if trimmed.starts_with('/') {
                "/".to_string()
            } else {
                trimmed.to_string()
            }
        } else {
            stripped.to_string()
        }
    }

    /// 计算歌曲路径相对于曲库根目录的 POSIX `/` 规范化相对路径。
    ///
    /// 同时兼容 `/` 与 `\` 分隔符及 Windows 盘符/目录大小写不敏感匹配（如 `D:\Music` 匹配 `d:/music/...`），
    /// 同时对 POSIX 路径保持严格大小写敏感。
    ///
    /// # 参数
    /// - `root`：曲库根目录路径
    /// - `song_path`：歌曲绝对路径
    ///
    /// # 返回值
    /// - `Option<String>`：属于该根目录时返回 `/` 分隔的相对路径，否则返回 `None`
    pub fn compute_relative_path(root: &Path, song_path: &Path) -> Option<String> {
        Self::compute_relative_path_str(root.to_str()?, song_path.to_str()?)
    }

    /// 字符串版跨平台相对路径计算。
    pub(crate) fn compute_relative_path_str(root: &str, song_path: &str) -> Option<String> {
        let (root_prefix, root_segs) = parse_cross_os_path(root)?;
        let (song_prefix, song_segs) = parse_cross_os_path(song_path)?;
        if root_prefix != song_prefix || song_segs.len() <= root_segs.len() {
            return None;
        }
        let case_insensitive = root_prefix.is_windows_style();
        for (r_seg, s_seg) in root_segs.iter().zip(song_segs.iter()) {
            let matched = if case_insensitive {
                r_seg.eq_ignore_ascii_case(s_seg)
            } else {
                r_seg == s_seg
            };
            if !matched {
                return None;
            }
        }
        let rest = &song_segs[root_segs.len()..];
        if rest.is_empty() {
            None
        } else {
            Some(rest.join("/"))
        }
    }

    /// 判断两个跨平台路径字符串是否指向同一目录（Windows 风格忽略分隔符与 ASCII 大小写，POSIX 保持精确匹配）。
    fn same_cross_os_path(a: &str, b: &str) -> bool {
        let (Some((pa, sa)), Some((pb, sb))) = (parse_cross_os_path(a), parse_cross_os_path(b))
        else {
            return a == b;
        };
        if pa != pb || sa.len() != sb.len() {
            return false;
        }
        let case_insensitive = pa.is_windows_style();
        sa.iter().zip(sb.iter()).all(|(lhs, rhs)| {
            if case_insensitive {
                lhs.eq_ignore_ascii_case(rhs)
            } else {
                lhs == rhs
            }
        })
    }

    /// 按目标根目录的路径风格（Windows 盘符/UNC 使用 `\`，POSIX 使用 `/`）拼接 POSIX 相对路径。
    pub(crate) fn join_relative_path_str(root: &str, relative_path: &str) -> String {
        let norm_root = Self::normalize_root_path(root);
        let segs: Vec<&str> = relative_path
            .split(['/', '\\'])
            .filter(|seg| !seg.is_empty() && *seg != ".")
            .collect();
        if segs.is_empty() {
            return norm_root;
        }
        if is_windows_style_path(&norm_root) {
            let joined = segs.join("\\");
            if norm_root.ends_with('\\') {
                format!("{norm_root}{joined}")
            } else {
                format!("{norm_root}\\{joined}")
            }
        } else {
            let joined = segs.join("/");
            if norm_root == "/" {
                format!("/{joined}")
            } else {
                format!("{norm_root}/{joined}")
            }
        }
    }

    /// 按规范化目录路径查询已注册的曲库根目录 ID。
    ///
    /// # 参数
    /// - `pool`：复用的 SQLite 连接池
    /// - `normalized_root`：已规范化的根目录路径
    ///
    /// # 返回值
    /// - `MeloResult<Option<i64>>`：已注册时返回根目录 ID
    pub(crate) async fn find_library_root_id_by_path(
        &self,
        pool: &SqlitePool,
        normalized_root: &str,
    ) -> MeloResult<Option<i64>> {
        sqlx::query_scalar::<_, i64>("SELECT id FROM library_roots WHERE path = ? LIMIT 1")
            .bind(normalized_root)
            .fetch_optional(pool)
            .await
            .map_err(db_error)
    }

    /// 构造用于精确匹配某根目录及其子路径的 SQL LIKE 模式（转义 `%`、`_`、`\`）。
    /// 对 Windows 盘符/UNC 路径同时生成正斜杠与反斜杠模式，兼容跨 OS 历史记录。
    fn root_like_patterns(normalized_root: &str) -> (String, String) {
        if normalized_root == "/" {
            return ("/%".to_string(), "/%".to_string());
        }
        if is_windows_style_path(normalized_root) {
            let slash_root = normalized_root.replace('\\', "/");
            let backslash_root = normalized_root.replace('/', "\\");
            let slash_escaped = escape_like_literal(&slash_root);
            let backslash_escaped = escape_like_literal(&backslash_root);
            let slash_pat = if slash_root.ends_with('/') {
                format!("{slash_escaped}%")
            } else {
                format!("{slash_escaped}/%")
            };
            let backslash_pat = if backslash_root.ends_with('\\') {
                format!("{backslash_escaped}%")
            } else {
                format!("{backslash_escaped}\\\\%")
            };
            return (slash_pat, backslash_pat);
        }
        let escaped = escape_like_literal(normalized_root);
        (format!("{escaped}/%"), format!("{escaped}\\\\%"))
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
        let auto_scrape_enabled: i64 = row.try_get("auto_scrape_enabled").unwrap_or(0);
        let auto_scrape_imported_after: Option<String> =
            row.try_get("auto_scrape_imported_after").unwrap_or(None);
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
            auto_scrape_enabled: auto_scrape_enabled != 0,
            auto_scrape_imported_after,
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
                    auto_scrape_enabled, auto_scrape_imported_after,
                    (SELECT COUNT(*) FROM songs s WHERE s.root_id = library_roots.id
                      OR s.path = library_roots.path
                      OR substr(s.path, 1, length(rtrim(library_roots.path, '/'))+1) = rtrim(library_roots.path, '/') || '/'
                      OR ((? OR instr(library_roots.path, char(92)) > 0)
                          AND substr(s.path, 1, length(rtrim(library_roots.path, char(92)))+1) = rtrim(library_roots.path, char(92)) || char(92))) AS song_count,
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
                    auto_scrape_enabled, auto_scrape_imported_after,
                    (SELECT COUNT(*) FROM songs s WHERE s.root_id = library_roots.id
                      OR s.path = library_roots.path
                      OR substr(s.path, 1, length(rtrim(library_roots.path, '/'))+1) = rtrim(library_roots.path, '/') || '/'
                      OR ((? OR instr(library_roots.path, char(92)) > 0)
                          AND substr(s.path, 1, length(rtrim(library_roots.path, char(92)))+1) = rtrim(library_roots.path, char(92)) || char(92))) AS song_count,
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

        // 启动时的 config.toml 种子同步（from_config=true）仅用于首次登记，绝不覆写用户在 UI 中已解锁的 read_only；
        // 手动重复 POST 登记（from_config=false）仍保留只允许收紧权限的安全约束（解除只读须走显式 PATCH）。
        let id=sqlx::query_scalar::<_,i64>(
            "INSERT INTO library_roots
             (path,name,read_only,enabled,from_config,created_at,updated_at)
             VALUES (?,?,?,?,?,?,?)
             ON CONFLICT(path) DO UPDATE SET
                from_config = max(library_roots.from_config,excluded.from_config),
                name = CASE WHEN excluded.from_config THEN COALESCE(library_roots.name,excluded.name)
                       ELSE COALESCE(excluded.name,library_roots.name) END,
                read_only = CASE WHEN excluded.from_config THEN library_roots.read_only
                            ELSE max(library_roots.read_only,excluded.read_only) END,
                enabled = CASE WHEN excluded.from_config THEN library_roots.enabled ELSE excluded.enabled END,
                updated_at=excluded.updated_at
             RETURNING id"
        ).bind(normalized).bind(clean_name).bind(read_only).bind(enabled).bind(from_config)
         .bind(&now).bind(&now).fetch_one(&pool).await.map_err(db_error)?;

        self.get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))
    }

    /// 更新指定曲库根目录的路径（整库迁移重绑）、名称、只读或启用状态。
    ///
    /// 当提供新的 `new_path` 时，会在同一 `BEGIN IMMEDIATE` 事务中更新 `library_roots.path`，
    /// 并基于 `relative_path`（或旧前缀剥离）重写该根目录下所有歌曲的 `path`、外置歌词与封面路径，
    /// 完整保留 `songs.id` 及全部歌单/历史/偏好关联。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    /// - `new_path`：可选新目录路径（必须存在且为目录）
    /// - `name`：可选更新名称（`Some(None)` 清空名称）
    /// - `read_only`：可选更新只读开关
    /// - `enabled`：可选更新启用开关
    ///
    /// # 返回值
    /// - `MeloResult<LibraryRootRecord>`：更新后的记录
    pub async fn update_library_root(
        &self,
        id: i64,
        new_path: Option<&str>,
        name: Option<Option<&str>>,
        read_only: Option<bool>,
        enabled: Option<bool>,
    ) -> MeloResult<LibraryRootRecord> {
        let pool = connect(&self.settings).await?;
        let now = crate::core::db::now_text();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db_error)?;

        let old_path: Option<String> =
            sqlx::query_scalar("SELECT path FROM library_roots WHERE id = ? LIMIT 1")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
        let Some(old_path) = old_path else {
            return Err(MeloError::Message(format!("library_root_not_found:{id}")));
        };

        let mut target_path = old_path.clone();
        if let Some(raw_new) = new_path {
            let normalized = Self::normalize_root_path(raw_new);
            if normalized.is_empty() {
                return Err(MeloError::Message("library_root_path_empty".to_string()));
            }
            if normalized != old_path {
                let conflict: Option<i64> = sqlx::query_scalar(
                    "SELECT id FROM library_roots WHERE path = ? AND id != ? LIMIT 1",
                )
                .bind(&normalized)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(db_error)?;
                if conflict.is_some() {
                    return Err(MeloError::Message("library_root_path_conflict".to_string()));
                }

                let (slash_pat, backslash_pat) = Self::root_like_patterns(&old_path);
                let song_rows = sqlx::query(
                    "SELECT id, root_id, path, relative_path, lyrics_source_path
                     FROM songs
                     WHERE root_id = ?
                        OR path = ?
                        OR path LIKE ? ESCAPE '\\'
                        OR path LIKE ? ESCAPE '\\'",
                )
                .bind(id)
                .bind(&old_path)
                .bind(slash_pat)
                .bind(backslash_pat)
                .fetch_all(&mut *tx)
                .await
                .map_err(db_error)?;

                let mut relocated_paths: HashMap<i64, String> = HashMap::new();
                for row in song_rows {
                    let song_id: i64 = row.try_get("id").map_err(db_error)?;
                    let song_root_id: Option<i64> = row.try_get("root_id").map_err(db_error)?;
                    let current_path: String = row.try_get("path").map_err(db_error)?;
                    let stored_rel: Option<String> =
                        row.try_get("relative_path").map_err(db_error)?;
                    // 仅对明确归属本 root_id 或精确命中旧根目录前缀的歌曲执行迁移，
                    // 防止 SQLite LIKE 的 ASCII 大小写折叠误伤 POSIX 下的其他目录。
                    let rel = if song_root_id == Some(id) {
                        match stored_rel.filter(|s| !s.is_empty()) {
                            Some(r) => r.replace('\\', "/"),
                            None => {
                                let Some(derived) =
                                    Self::compute_relative_path_str(&old_path, &current_path)
                                else {
                                    continue;
                                };
                                derived
                            }
                        }
                    } else {
                        let Some(derived) =
                            Self::compute_relative_path_str(&old_path, &current_path)
                        else {
                            continue;
                        };
                        derived
                    };
                    let rebound_path = Self::join_relative_path_str(&normalized, &rel);
                    let lyrics_path: Option<String> =
                        row.try_get("lyrics_source_path").map_err(db_error)?;
                    let rebound_lyrics = lyrics_path.map(|lp| {
                        Self::compute_relative_path_str(&old_path, &lp)
                            .map(|lrel| Self::join_relative_path_str(&normalized, &lrel))
                            .unwrap_or(lp)
                    });

                    sqlx::query(
                        "UPDATE songs
                         SET path = ?,
                             root_id = ?,
                             relative_path = ?,
                             lyrics_source_path = ?,
                             updated_at = ?
                         WHERE id = ?",
                    )
                    .bind(&rebound_path)
                    .bind(id)
                    .bind(&rel)
                    .bind(&rebound_lyrics)
                    .bind(&now)
                    .bind(song_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    relocated_paths.insert(song_id, rebound_path);
                }

                // 同步重绑外置封面 source_path，并清空受影响封面的旧机器 cache_path（按需重建本地缓存）。
                if !relocated_paths.is_empty() {
                    sqlx::query(
                        "UPDATE artwork_refs
                         SET cache_path = NULL, updated_at = ?
                         WHERE cache_path IS NOT NULL
                           AND (
                               (owner_kind = 'song' AND owner_id IN (SELECT id FROM songs WHERE root_id = ?))
                               OR embedded_song_id IN (SELECT id FROM songs WHERE root_id = ?)
                               OR (owner_kind = 'album' AND owner_id IN (SELECT DISTINCT album_id FROM songs WHERE root_id = ? AND album_id IS NOT NULL))
                           )",
                    )
                    .bind(&now)
                    .bind(id)
                    .bind(id)
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_error)?;

                    let art_rows = sqlx::query(
                        "SELECT id, source_path FROM artwork_refs WHERE source_path IS NOT NULL",
                    )
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    for art in art_rows {
                        let art_id: i64 = art.try_get("id").map_err(db_error)?;
                        let src: String = art.try_get("source_path").map_err(db_error)?;
                        if let Some(arel) = Self::compute_relative_path_str(&old_path, &src) {
                            let rebound_src = Self::join_relative_path_str(&normalized, &arel);
                            sqlx::query(
                                "UPDATE artwork_refs
                                 SET source_path = ?, cache_path = NULL, updated_at = ?
                                 WHERE id = ?",
                            )
                            .bind(&rebound_src)
                            .bind(&now)
                            .bind(art_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(db_error)?;
                        }
                    }

                    // 同步更新 albums.source_dir，避免专辑来源目录仍指向旧机器路径。
                    let album_rows = sqlx::query(
                        "SELECT id, source_dir FROM albums WHERE source_dir IS NOT NULL",
                    )
                    .fetch_all(&mut *tx)
                    .await
                    .map_err(db_error)?;
                    for album in album_rows {
                        let album_id: i64 = album.try_get("id").map_err(db_error)?;
                        let src_dir: String = album.try_get("source_dir").map_err(db_error)?;
                        let rebound_dir = if Self::same_cross_os_path(&src_dir, &old_path) {
                            Some(normalized.clone())
                        } else {
                            Self::compute_relative_path_str(&old_path, &src_dir)
                                .map(|drel| Self::join_relative_path_str(&normalized, &drel))
                        };
                        if let Some(new_dir) = rebound_dir
                            && new_dir != src_dir
                        {
                            sqlx::query(
                                "UPDATE albums SET source_dir = ?, updated_at = ? WHERE id = ?",
                            )
                            .bind(&new_dir)
                            .bind(&now)
                            .bind(album_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(db_error)?;
                        }
                    }
                }

                // 同步重写播放会话队列快照路径，确保跨机迁移后首开即可恢复上次播放会话。
                let session_rows =
                    sqlx::query("SELECT id, song_id, path FROM player_session_items")
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(db_error)?;
                for item in session_rows {
                    let item_id: i64 = item.try_get("id").map_err(db_error)?;
                    let song_id: i64 = item.try_get("song_id").map_err(db_error)?;
                    let item_path: String = item.try_get("path").map_err(db_error)?;
                    let rebound_item_path = relocated_paths.get(&song_id).cloned().or_else(|| {
                        Self::compute_relative_path_str(&old_path, &item_path)
                            .map(|srel| Self::join_relative_path_str(&normalized, &srel))
                    });
                    if let Some(new_item_path) = rebound_item_path
                        && new_item_path != item_path
                    {
                        sqlx::query("UPDATE player_session_items SET path = ? WHERE id = ?")
                            .bind(&new_item_path)
                            .bind(item_id)
                            .execute(&mut *tx)
                            .await
                            .map_err(db_error)?;
                    }
                }

                target_path = normalized;
            }
        }

        // 只更新显式字段，避免并发改名把旧的权限快照写回去。
        sqlx::query(
            "UPDATE library_roots SET
               path = ?,
               name = CASE WHEN ? THEN ? ELSE name END,
               read_only = COALESCE(?, read_only), enabled = COALESCE(?, enabled),
               updated_at = ? WHERE id = ?",
        )
        .bind(&target_path)
        .bind(name.is_some())
        .bind(name.flatten().map(str::trim).filter(|s| !s.is_empty()))
        .bind(read_only)
        .bind(enabled)
        .bind(&now)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;

        tx.commit().await.map_err(db_error)?;

        self.get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))
    }

    /// 更新指定曲库根目录的自动刮削策略（开关与「仅对开启后新入库曲目生效」时间线）。
    ///
    /// # 参数
    /// - `id`：根目录 ID
    /// - `auto_scrape_enabled`：可选更新自动刮削总开关
    /// - `auto_scrape_only_new`：可选更新是否仅针对新入库曲目（`Some(true)` 若尚无时间线则记录当前时刻；`Some(false)` 清空时间线）
    ///
    /// # 返回值
    /// - `MeloResult<LibraryRootRecord>`：更新后的根目录记录
    pub async fn update_library_root_auto_scrape(
        &self,
        id: i64,
        auto_scrape_enabled: Option<bool>,
        auto_scrape_only_new: Option<bool>,
    ) -> MeloResult<LibraryRootRecord> {
        let Some(current) = self.get_library_root(id).await? else {
            return Err(MeloError::Message(format!("library_root_not_found:{id}")));
        };
        let next_enabled = auto_scrape_enabled.unwrap_or(current.auto_scrape_enabled);
        let now = crate::core::db::now_text();
        let next_imported_after = match auto_scrape_only_new {
            Some(true) => current
                .auto_scrape_imported_after
                .or_else(|| Some(now.clone())),
            Some(false) => None,
            None => current.auto_scrape_imported_after,
        };
        let pool = connect(&self.settings).await?;
        sqlx::query(
            "UPDATE library_roots
             SET auto_scrape_enabled = ?,
                 auto_scrape_imported_after = ?,
                 updated_at = ?
             WHERE id = ?",
        )
        .bind(if next_enabled { 1_i64 } else { 0_i64 })
        .bind(next_imported_after)
        .bind(&now)
        .bind(id)
        .execute(&pool)
        .await
        .map_err(db_error)?;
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

    /// 全链路唯一的路径只读保护判定真源（单目录优先，全局运行态默认只读兜底）：
    /// 1. 优先匹配 SQLite `library_roots` 中已注册的目录（含符号链接 canonicalize 校验与最长前缀优先）；
    ///    只要目标文件命中已注册目录，直接以该目录在 SQLite 中的 `read_only` 为准，彻底消除 `config.toml` 内存旧值二次拦截；
    /// 2. 仅对尚未同步进 `library_roots` 的声明式配置目录作回退补充；
    /// 3. 未归属任何已注册目录的路径，回落至运行态有效默认只读开关（`server_runtime_settings.default_read_only` -> `settings.library.read_only`）。
    ///
    /// # 参数
    /// - `path`：目标音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：受只读保护禁止写入时返回 `true`
    pub async fn resolve_path_read_only(&self, path: &Path) -> MeloResult<bool> {
        let pool = connect(&self.settings).await?;
        let db_rows =
            sqlx::query_as::<_, (String, i64)>("SELECT path, read_only FROM library_roots")
                .fetch_all(&pool)
                .await
                .map_err(db_error)?;
        let default_read_only = self.effective_default_read_only_with_pool(&pool).await?;

        let mut db_normalized = std::collections::HashSet::with_capacity(db_rows.len());
        let mut candidates: Vec<(String, bool)> = Vec::with_capacity(db_rows.len());
        for (raw_path, ro) in db_rows {
            let norm = Self::normalize_root_path(&raw_path);
            if !norm.is_empty() {
                db_normalized.insert(norm.clone());
                candidates.push((norm, ro != 0));
            }
        }
        // 仅补充尚未同步入 SQLite 的声明式种子目录，已入库目录一律以 SQLite 运行态为准
        for cfg_root in &self.settings.library.roots {
            let norm = Self::normalize_root_path(&cfg_root.path);
            if !norm.is_empty() && !db_normalized.contains(&norm) {
                candidates.push((norm, cfg_root.read_only));
            }
        }

        if candidates.is_empty() {
            return Ok(default_read_only);
        }

        let absolute = std::path::absolute(path).map_err(|_| MeloError::LibraryReadOnly)?;
        tokio::task::spawn_blocking(move || {
            // 对尚未创建的目标，解析最近的真实祖先并补回缺失后缀，防符号链接穿越绕过保护。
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

            let mut best_match: Option<(usize, bool)> = None;
            for (root_str, is_ro) in candidates {
                let raw = std::path::absolute(&root_str).map_err(|_| MeloError::LibraryReadOnly)?;
                let canonical = raw.canonicalize().ok();
                let matched_len = if let Some(ref canon) = canonical
                    && resolved.starts_with(canon)
                {
                    Some(canon.as_os_str().len())
                } else if resolved.starts_with(&raw) || absolute.starts_with(&raw) {
                    Some(raw.as_os_str().len())
                } else {
                    None
                };

                if let Some(len) = matched_len {
                    match best_match {
                        None => best_match = Some((len, is_ro)),
                        Some((best_len, _)) if len > best_len => {
                            best_match = Some((len, is_ro));
                        }
                        Some((best_len, best_ro)) if len == best_len => {
                            // 同路径重叠时保守取只读
                            best_match = Some((len, best_ro || is_ro));
                        }
                        _ => {}
                    }
                }
            }

            Ok(best_match.map(|(_, ro)| ro).unwrap_or(default_read_only))
        })
        .await
        .map_err(|e| MeloError::Message(e.to_string()))?
    }

    /// 检查给定音频路径是否受只读保护（兼容旧调用点，统一委托给 `resolve_path_read_only`）。
    ///
    /// # 参数
    /// - `path`：目标音频文件路径
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：受只读保护时返回 `true`
    pub async fn is_path_under_read_only_root(&self, path: &Path) -> MeloResult<bool> {
        self.resolve_path_read_only(path).await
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
            "SELECT id, path, file_size, file_mtime, scan_fingerprint, root_id, relative_path, audio_hash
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
                root_id: row.try_get("root_id").map_err(db_error)?,
                relative_path: row.try_get("relative_path").map_err(db_error)?,
                audio_hash: row.try_get("audio_hash").map_err(db_error)?,
            };
            // SQL LIKE 只选出候选集：按跨平台组件语义精确过滤，POSIX 大小写敏感目录绝不误伤。
            if Self::same_cross_os_path(&path, &normalized)
                || Self::compute_relative_path_str(&normalized, &path).is_some()
            {
                map.insert(path, fp);
            }
        }
        Ok(map)
    }
}
