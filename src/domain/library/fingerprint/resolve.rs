//! 重复曲目组的忽略/取消忽略标记与安全归并清理执行。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use sqlx::Row;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};

use super::matcher::canonical_pair;
use super::types::{ResolveDuplicateRequest, ResolveDuplicateResult};

/// 将指定一组曲目两两标记为「忽略 / 非重复」（如 Live 版与录音室版），持久化到 SQLite。
///
/// # 参数
/// - `settings`：全局配置
/// - `song_ids`：需要互相忽略的曲目 ID 列表（至少 2 个）
/// - `reason`：可选忽略原因备注
///
/// # 返回值
/// - `MeloResult<u64>`：写入的配对数量
pub async fn dismiss_duplicate_group(
    settings: &Settings,
    song_ids: &[i64],
    reason: Option<&str>,
) -> MeloResult<u64> {
    let mut unique: Vec<i64> = song_ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() < 2 {
        return Err(MeloError::Message(
            "至少需要 2 首歌曲才能标记为非重复".to_string(),
        ));
    }

    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    let clean_reason = reason.map(str::trim).filter(|s| !s.is_empty());
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut count = 0u64;
    for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            let (a, b) = canonical_pair(unique[i], unique[j]);
            sqlx::query(
                "INSERT INTO duplicate_dismissals (song_id_a, song_id_b, reason, created_at)
                 VALUES (?, ?, ?, ?)
                 ON CONFLICT(song_id_a, song_id_b) DO UPDATE SET
                    reason = COALESCE(excluded.reason, duplicate_dismissals.reason),
                    created_at = excluded.created_at",
            )
            .bind(a)
            .bind(b)
            .bind(clean_reason)
            .bind(&now)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            count += 1;
        }
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(count)
}

/// 撤销指定一组曲目的「忽略 / 非重复」标记。
///
/// # 参数
/// - `settings`：全局配置
/// - `song_ids`：需要撤销忽略的曲目 ID 列表（至少 2 个）
///
/// # 返回值
/// - `MeloResult<u64>`：删除的忽略配对数量
pub async fn undismiss_duplicate_group(settings: &Settings, song_ids: &[i64]) -> MeloResult<u64> {
    let mut unique: Vec<i64> = song_ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() < 2 {
        return Err(MeloError::Message(
            "至少需要 2 首歌曲才能撤销忽略".to_string(),
        ));
    }

    let pool = connect(settings).await?;
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut removed = 0u64;
    for i in 0..unique.len() {
        for j in (i + 1)..unique.len() {
            let (a, b) = canonical_pair(unique[i], unique[j]);
            let res = sqlx::query(
                "DELETE FROM duplicate_dismissals WHERE song_id_a = ? AND song_id_b = ?",
            )
            .bind(a)
            .bind(b)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            removed += res.rows_affected();
        }
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(removed)
}

/// 非只读模式下安全清理重复副本：
/// 1. 严格校验待清理曲目所在曲库根非只读（只读直接拒绝，严守只读保护底线）；
/// 2. 绝不直接永久删除原文件，而是移动到 `<data_dir>/trash/duplicates/` 隔离回收站并落盘恢复元信息；
/// 3. 可选在 SQLite 事务内合并收藏、最高星级、静态歌单条目与听歌记录到保留曲目，避免删完歌单断链；
/// 4. 清理被移出副本的数据库索引行。
///
/// # 参数
/// - `settings`：全局配置
/// - `req`：保留曲目与待清理副本清单
///
/// # 返回值
/// - `MeloResult<ResolveDuplicateResult>`：清理与记录合并结果摘要
pub async fn resolve_duplicate_group(
    settings: &Settings,
    req: &ResolveDuplicateRequest,
) -> MeloResult<ResolveDuplicateResult> {
    // 汇总本组所有保留曲目（主保留曲目 + 可选多选共同保留曲目），严防误删任何已选保留项
    let mut kept_ids: Vec<i64> = req.kept_song_ids.clone();
    kept_ids.push(req.keep_song_id);
    kept_ids.sort_unstable();
    kept_ids.dedup();
    let kept_set: HashSet<i64> = kept_ids.iter().copied().collect();

    let mut remove_ids: Vec<i64> = req
        .remove_song_ids
        .iter()
        .copied()
        .filter(|id| !kept_set.contains(id))
        .collect();
    remove_ids.sort_unstable();
    remove_ids.dedup();

    if remove_ids.is_empty() {
        return Err(MeloError::Message(
            "请至少选择 1 首不同于保留版本的重复副本".to_string(),
        ));
    }

    let pool = connect(settings).await?;

    // 校验保留曲目存在
    let keep_row = sqlx::query(
        "SELECT id, path, title, is_favorite, rating, rated_at, audio_hash FROM songs WHERE id = ?",
    )
    .bind(req.keep_song_id)
    .fetch_optional(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?
    .ok_or_else(|| MeloError::Message(format!("保留曲目 #{} 不存在", req.keep_song_id)))?;

    let db_err = |err: sqlx::Error| MeloError::Message(err.to_string());
    let mut merged_fav = keep_row.try_get::<i64, _>("is_favorite").map_err(db_err)? != 0;
    let mut merged_rating: i64 = keep_row.try_get("rating").map_err(db_err)?;
    let mut merged_rated_at: Option<String> = keep_row.try_get("rated_at").map_err(db_err)?;
    let keep_audio_hash: Option<String> = keep_row.try_get("audio_hash").map_err(db_err)?;

    // 预校验全部待移除曲目的存在性与只读保护状态
    struct TargetToTrash {
        song_id: i64,
        title: String,
        path: PathBuf,
        is_favorite: bool,
        rating: i64,
        rated_at: Option<String>,
    }

    let repo = crate::domain::library::repository::LibraryRepository::new(settings.clone());
    let default_read_only = repo.effective_default_read_only_with_pool(&pool).await?;

    let mut targets = Vec::with_capacity(remove_ids.len());
    for song_id in &remove_ids {
        let row = sqlx::query(
            "SELECT s.id, s.title, s.path, s.is_favorite, s.rating, s.rated_at,
                    COALESCE(lr.read_only, ?) AS read_only,
                    lr.name AS root_name
             FROM songs s
             LEFT JOIN library_roots lr ON lr.id = s.root_id
             WHERE s.id = ?",
        )
        .bind(if default_read_only { 1i64 } else { 0i64 })
        .bind(*song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?
        .ok_or_else(|| MeloError::Message(format!("待清理曲目 #{song_id} 不存在")))?;

        let target_path = PathBuf::from(row.try_get::<String, _>("path").map_err(db_err)?);
        let root_read_only = row.try_get::<i64, _>("read_only").map_err(db_err)? != 0;
        let path_read_only = repo.resolve_path_read_only(&target_path).await?;
        if root_read_only || path_read_only {
            return Err(MeloError::LibraryReadOnly);
        }

        targets.push(TargetToTrash {
            song_id: row.try_get("id").map_err(db_err)?,
            title: row.try_get("title").map_err(db_err)?,
            path: target_path,
            is_favorite: row.try_get::<i64, _>("is_favorite").map_err(db_err)? != 0,
            rating: row.try_get("rating").map_err(db_err)?,
            rated_at: row.try_get("rated_at").map_err(db_err)?,
        });
    }

    // 1. 先安全移动音频原文件至 Melo 数据目录隔离回收站（测试时自动隔离在临时目录内）
    let data_base_dir = settings
        .database
        .path
        .as_std_path()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let trash_dir = data_base_dir.join("trash").join("duplicates");
    fs::create_dir_all(&trash_dir)
        .map_err(|err| MeloError::Message(format!("创建隔离回收站目录失败: {err}")))?;

    let stamp = chrono_safe_stamp();
    let mut trash_paths = Vec::with_capacity(targets.len());

    for target in &targets {
        if target.path.exists() {
            let file_name = target
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("audio.bin");
            let safe_name: String = file_name
                .chars()
                .map(|c| if c == '/' || c == '\\' { '_' } else { c })
                .collect();
            let dest = trash_dir.join(format!("{stamp}_song{}_{safe_name}", target.song_id));
            move_file_safely(&target.path, &dest)?;

            // 同步写一份隔离恢复元信息 JSON，方便用户随时找回原路径
            let meta_path = dest.with_extension(format!(
                "{}.meta.json",
                dest.extension().and_then(|e| e.to_str()).unwrap_or("audio")
            ));
            let meta_json = serde_json::json!({
                "song_id": target.song_id,
                "title": target.title,
                "original_path": target.path.to_string_lossy(),
                "trash_path": dest.to_string_lossy(),
                "kept_song_id": req.keep_song_id,
                "trashed_at": crate::core::db::now_text(),
            });
            let _ = fs::write(
                &meta_path,
                serde_json::to_string_pretty(&meta_json).unwrap_or_default(),
            );
            trash_paths.push(dest.to_string_lossy().into_owned());
        }
    }

    // 2. 在 SQLite 事务中合并元数据记录并删除旧索引行
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut moved_playlist_items = 0u64;
    let mut moved_play_events = 0u64;

    for target in &targets {
        if req.merge_metadata {
            if target.is_favorite {
                merged_fav = true;
            }
            if target.rating > merged_rating {
                merged_rating = target.rating;
                merged_rated_at = target.rated_at.clone().or(merged_rated_at);
            }

            // 合并静态歌单引用（避免同一歌单重复包含保留曲目）
            let entries = sqlx::query_as::<_, (i64, i64)>(
                "SELECT id, playlist_id FROM playlist_entries WHERE song_id = ?",
            )
            .bind(target.song_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

            for (entry_id, playlist_id) in entries {
                let already_exists = sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*) FROM playlist_entries WHERE playlist_id = ? AND song_id = ?",
                )
                .bind(playlist_id)
                .bind(req.keep_song_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

                if already_exists > 0 {
                    sqlx::query("DELETE FROM playlist_entries WHERE id = ?")
                        .bind(entry_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                } else {
                    sqlx::query("UPDATE playlist_entries SET song_id = ? WHERE id = ?")
                        .bind(req.keep_song_id)
                        .bind(entry_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;
                    moved_playlist_items += 1;
                }
            }

            // 迁移听歌事件流水
            let pe_res = sqlx::query(
                "UPDATE play_events
                 SET song_id = ?, audio_hash = COALESCE(?, audio_hash)
                 WHERE song_id = ?",
            )
            .bind(req.keep_song_id)
            .bind(&keep_audio_hash)
            .bind(target.song_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
            moved_play_events += pe_res.rows_affected();

            // 合并最近播放记录（保留较新的播放时间）
            if let Some((played_at, source)) = sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT played_at, source FROM play_history WHERE song_id = ?",
            )
            .bind(target.song_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            {
                let keep_played_at: Option<String> =
                    sqlx::query_scalar("SELECT played_at FROM play_history WHERE song_id = ?")
                        .bind(req.keep_song_id)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(|err| MeloError::Message(err.to_string()))?;

                if keep_played_at
                    .as_deref()
                    .is_none_or(|k| played_at.as_str() > k)
                {
                    sqlx::query(
                        "INSERT INTO play_history (song_id, played_at, source)
                         VALUES (?, ?, ?)
                         ON CONFLICT(song_id) DO UPDATE SET
                            played_at = excluded.played_at,
                            source = COALESCE(excluded.source, play_history.source)",
                    )
                    .bind(req.keep_song_id)
                    .bind(&played_at)
                    .bind(&source)
                    .execute(&mut *tx)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                }
            }
        }

        // 删除已移入回收站副本的曲目索引（触发级联清理 song_fingerprints / artwork_refs / duplicate_dismissals）
        sqlx::query("DELETE FROM songs WHERE id = ?")
            .bind(target.song_id)
            .execute(&mut *tx)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    let now = crate::core::db::now_text();
    if req.merge_metadata {
        sqlx::query(
            "UPDATE songs
             SET is_favorite = ?, rating = ?, rated_at = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(if merged_fav { 1i64 } else { 0i64 })
        .bind(merged_rating)
        .bind(&merged_rated_at)
        .bind(&now)
        .bind(req.keep_song_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    }

    // 若用户保留了 2 首及以上版本（如原专辑 + 精选集），自动将共同保留的曲目两两记入忽略表
    let mut dismissed_kept_pairs = 0u64;
    if req.dismiss_kept_pairs && kept_ids.len() >= 2 {
        for i in 0..kept_ids.len() {
            for j in (i + 1)..kept_ids.len() {
                let (a, b) = canonical_pair(kept_ids[i], kept_ids[j]);
                sqlx::query(
                    "INSERT INTO duplicate_dismissals (song_id_a, song_id_b, reason, created_at)
                     VALUES (?, ?, ?, ?)
                     ON CONFLICT(song_id_a, song_id_b) DO UPDATE SET
                        reason = excluded.reason,
                        created_at = excluded.created_at",
                )
                .bind(a)
                .bind(b)
                .bind("用户选择共同保留（多版本/多专辑）")
                .bind(&now)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
                dismissed_kept_pairs += 1;
            }
        }
    }

    tx.commit()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(ResolveDuplicateResult {
        keep_song_id: req.keep_song_id,
        trashed_count: targets.len() as u64,
        trash_paths,
        merged_favorites: merged_fav,
        merged_rating,
        moved_playlist_items,
        moved_play_events,
        dismissed_kept_pairs,
    })
}

/// 生成文件安全时间戳（纯数字，避免冒号在 Windows/跨文件系统路径中非法）。
fn chrono_safe_stamp() -> String {
    let now = crate::core::db::now_text();
    now.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(15)
        .collect()
}

/// 安全移动文件：优先同卷原子 `rename`，跨文件系统时走 `copy -> 校验长度 -> remove`。
fn move_file_safely(src: &Path, dst: &Path) -> MeloResult<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            let src_len = fs::metadata(src)
                .map_err(|err| MeloError::Message(format!("读取源文件信息失败: {err}")))?
                .len();
            let copied = fs::copy(src, dst)
                .map_err(|err| MeloError::Message(format!("复制到隔离回收站失败: {err}")))?;
            if copied != src_len {
                let _ = fs::remove_file(dst);
                return Err(MeloError::Message(
                    "隔离回收站复制校验字节数不一致，已中止移出原文件".to_string(),
                ));
            }
            fs::remove_file(src)
                .map_err(|err| MeloError::Message(format!("移除源路径失败: {err}")))?;
            Ok(())
        }
    }
}
