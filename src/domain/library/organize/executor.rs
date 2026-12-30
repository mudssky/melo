//! 曲库路径整理的原子文件移动/校验复制、失败回滚、空目录清理与数据库同步执行。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::repository::LibraryRepository;

use super::planner::{PlannedSongMove, compute_organize_plan, fold_path_key};
use super::types::{
    OrganizeApplyErrorItem, OrganizeApplyRequest, OrganizeApplyResponse, OrganizeItemStatus,
    OrganizeSidecarAction,
};

/// 跨进程/线程唯一的临时文件名递增计数器。
static TEMP_NONCE: AtomicU64 = AtomicU64::new(1);

/// 计算文件的整文件 SHA-256 哈希（用于跨卷复制后完整性校验）。
fn file_sha256(path: &Path) -> MeloResult<[u8; 32]> {
    let mut file = fs::File::open(path)
        .map_err(|err| MeloError::Message(format!("open_for_hash_failed:{err}")))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| MeloError::Message(format!("read_for_hash_failed:{err}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

/// 生成位于目标目录内的安全临时中转路径。
fn build_temp_sibling_path(target: &Path) -> MeloResult<PathBuf> {
    let parent = target
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_target_parent".to_string()))?;
    let nonce = TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let ext = target.extension().and_then(|e| e.to_str()).unwrap_or("tmp");
    Ok(parent.join(format!(".melo-org-{pid}-{nonce}.{ext}")))
}

/// 原子移动单个文件：
/// 1. 自动创建目标父目录；
/// 2. 若仅大小写变化（`a.flac -> A.flac`），先经同目录临时名两步中转，兼容大小写不敏感文件系统；
/// 3. 同卷优先 `fs::rename`；
/// 4. 跨卷降级为「复制到目标同目录临时文件 -> SHA-256 整文件校验 -> 原子 `rename` -> 清理源文件」。
fn move_file_atomic_with_verify(src: &Path, dst: &Path) -> MeloResult<()> {
    if src == dst {
        return Ok(());
    }
    if dst.components().any(|c| c == Component::ParentDir) {
        return Err(MeloError::Message("unsafe_target_path".to_string()));
    }
    let parent = dst
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_target_parent".to_string()))?;
    fs::create_dir_all(parent)
        .map_err(|err| MeloError::Message(format!("create_target_dir_failed:{err}")))?;

    // 仅大小写变更时走两步中转，避免大小写不敏感 FS 下 rename 静默失效或误判已存在
    if fold_path_key(src) == fold_path_key(dst) {
        let staging = build_temp_sibling_path(dst)?;
        fs::rename(src, &staging)
            .map_err(|err| MeloError::Message(format!("case_rename_stage1_failed:{err}")))?;
        if let Err(err) = fs::rename(&staging, dst) {
            let _ = fs::rename(&staging, src);
            return Err(MeloError::Message(format!(
                "case_rename_stage2_failed:{err}"
            )));
        }
        return Ok(());
    }

    if dst.exists() {
        return Err(MeloError::Message(format!(
            "target_already_exists:{}",
            dst.display()
        )));
    }

    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            let src_hash = file_sha256(src)?;
            let staging = build_temp_sibling_path(dst)?;
            if let Err(err) = fs::copy(src, &staging) {
                let _ = fs::remove_file(&staging);
                return Err(MeloError::Message(format!(
                    "cross_volume_copy_failed:{err}"
                )));
            }
            let copied_hash = match file_sha256(&staging) {
                Ok(h) => h,
                Err(err) => {
                    let _ = fs::remove_file(&staging);
                    return Err(err);
                }
            };
            if copied_hash != src_hash {
                let _ = fs::remove_file(&staging);
                return Err(MeloError::Message(
                    "cross_volume_hash_mismatch: aborted source removal".to_string(),
                ));
            }
            if let Err(err) = fs::rename(&staging, dst) {
                let _ = fs::remove_file(&staging);
                return Err(MeloError::Message(format!(
                    "cross_volume_commit_failed:{err}"
                )));
            }
            if let Err(err) = fs::remove_file(src) {
                // 极少见：源文件移除失败时撤回目标，防止双份残留
                let _ = fs::remove_file(dst);
                return Err(MeloError::Message(format!(
                    "cross_volume_remove_source_failed:{err}"
                )));
            }
            Ok(())
        }
    }
}

/// 原子复制单个文件（用于目录共享封面按需复制），不改动源文件。
fn copy_file_atomic(src: &Path, dst: &Path) -> MeloResult<()> {
    let parent = dst
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_target_parent".to_string()))?;
    fs::create_dir_all(parent)
        .map_err(|err| MeloError::Message(format!("create_target_dir_failed:{err}")))?;
    if dst.exists() {
        return Ok(());
    }
    let staging = build_temp_sibling_path(dst)?;
    if let Err(err) = fs::copy(src, &staging) {
        let _ = fs::remove_file(&staging);
        return Err(MeloError::Message(format!("copy_dir_cover_failed:{err}")));
    }
    if let Err(err) = fs::rename(&staging, dst) {
        let _ = fs::remove_file(&staging);
        return Err(MeloError::Message(format!("commit_dir_cover_failed:{err}")));
    }
    Ok(())
}

/// 将单首曲目中已移出或复制的磁盘文件逆序回滚回原位。
fn rollback_track_fs_ops(moved_pairs: &[(PathBuf, PathBuf)], copied_files: &[PathBuf]) {
    for copied in copied_files.iter().rev() {
        let _ = fs::remove_file(copied);
    }
    for (src, dst) in moved_pairs.iter().rev() {
        let _ = move_file_atomic_with_verify(dst, src);
    }
}

/// 清理源曲库根目录内部彻底变空的目录（从深到浅递归向上，绝不删除曲库根目录本身）。
fn prune_empty_source_dirs(dirs_with_roots: &[(PathBuf, PathBuf)]) -> usize {
    // 按路径深度倒序去重，先删最深叶子目录
    let mut by_depth: BTreeMap<usize, Vec<(PathBuf, PathBuf)>> = BTreeMap::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for (dir, root) in dirs_with_roots {
        if seen.insert(dir.clone()) {
            let depth = dir.components().count();
            by_depth
                .entry(depth)
                .or_default()
                .push((dir.clone(), root.clone()));
        }
    }

    let mut pruned = 0usize;
    for (_, list) in by_depth.into_iter().rev() {
        for (start_dir, root) in list {
            let mut cursor = start_dir;
            while cursor != root && cursor.starts_with(&root) {
                match fs::remove_dir(&cursor) {
                    Ok(()) => {
                        pruned += 1;
                        match cursor.parent() {
                            Some(p) => cursor = p.to_path_buf(),
                            None => break,
                        }
                    }
                    Err(_) => break,
                }
            }
        }
    }
    pruned
}

/// 执行按模板路径整理（成组原子移动音频与同名 Sidecar，并事务同步 SQLite 保持不断链）。
///
/// 安全保证：
/// - 任一曲目或目标根目录处于只读保护时直接拒绝并返回 `MeloError::LibraryReadOnly`（HTTP 403）；
/// - 传入 `expected_plan_hash` 时与当前重算计划核对，不一致时返回 `organize_plan_stale`（HTTP 409）；
/// - 同一批次内自动处理链式移动顺序（如 `A -> B`、`B -> C`）；
/// - 单首曲目任一 Sidecar 或 SQLite 更新失败时，自动将该首已移出的磁盘文件逆序回滚回原位。
///
/// # 参数
/// - `settings`：全局配置
/// - `request`：执行请求参数
///
/// # 返回值
/// - `MeloResult<OrganizeApplyResponse>`：执行统计与失败明细
pub async fn apply_library_organize(
    settings: &Settings,
    request: &OrganizeApplyRequest,
) -> MeloResult<OrganizeApplyResponse> {
    let plan = compute_organize_plan(
        settings,
        &request.template,
        &request.rules,
        request.root_id,
        request.song_ids.as_deref(),
        request.target_root_id,
        request.conflict_policy,
        request.copy_dir_cover,
    )
    .await?;

    if plan.blocked_by_read_only {
        return Err(MeloError::LibraryReadOnly);
    }

    if let Some(expected) = request
        .expected_plan_hash
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && expected != plan.plan_hash
    {
        return Err(MeloError::Message("organize_plan_stale".to_string()));
    }

    let unchanged_songs = plan.unchanged_count;
    let skipped_songs =
        plan.skipped_conflict_count + plan.skipped_missing_count + plan.skipped_no_root_count;

    // 抽出所有待移动条目，按依赖顺序排好（目标路径撞上另一首源路径时，先移后一首；真环则通过临时名解环）
    let mut movables: Vec<PlannedSongMove> = plan
        .entries
        .into_iter()
        .filter(|e| {
            matches!(
                e.preview.status,
                OrganizeItemStatus::Move | OrganizeItemStatus::ConflictRenamed
            )
        })
        .collect();

    if movables.is_empty() {
        return Ok(OrganizeApplyResponse {
            plan_hash: plan.plan_hash,
            moved_songs: 0,
            moved_sidecars: 0,
            unchanged_songs,
            skipped_songs,
            failed_songs: 0,
            pruned_empty_dirs: 0,
            errors: Vec::new(),
        });
    }

    // 简单拓扑排序：优先执行「目标路径不在剩余源路径集合中」的曲目
    let mut ordered = Vec::with_capacity(movables.len());
    let mut staged_ring_moves: HashMap<i64, PathBuf> = HashMap::new();
    while !movables.is_empty() {
        let remaining_sources: HashSet<String> = movables
            .iter()
            .map(|m| fold_path_key(Path::new(&m.preview.source_path)))
            .collect();

        let ready_idx = movables.iter().position(|m| {
            let src_k = fold_path_key(Path::new(&m.preview.source_path));
            let dst_k = fold_path_key(Path::new(&m.preview.target_path));
            dst_k == src_k || !remaining_sources.contains(&dst_k)
        });

        if let Some(idx) = ready_idx {
            ordered.push(movables.remove(idx));
        } else {
            // 遇到交换环（例如 A -> B 且 B -> A）：先将首条音频中转至同目录临时文件打破循环
            let entry = movables.remove(0);
            let src = PathBuf::from(&entry.preview.source_path);
            let tmp = build_temp_sibling_path(&src)?;
            move_file_atomic_with_verify(&src, &tmp)?;
            staged_ring_moves.insert(entry.preview.song_id, tmp);
            ordered.push(entry);
        }
    }

    let pool = connect(settings).await?;
    let mut moved_songs = 0usize;
    let mut moved_sidecars = 0usize;
    let mut errors: Vec<OrganizeApplyErrorItem> = Vec::new();
    let mut prune_candidates: Vec<(PathBuf, PathBuf)> = Vec::new();

    for entry in ordered {
        let song_id = entry.preview.song_id;
        let orig_source = PathBuf::from(&entry.preview.source_path);
        let actual_source = staged_ring_moves
            .remove(&song_id)
            .unwrap_or_else(|| orig_source.clone());
        let target_path = PathBuf::from(&entry.preview.target_path);

        let mut moved_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut copied_files: Vec<PathBuf> = Vec::new();
        let mut sidecar_path_map: HashMap<String, String> = HashMap::new();

        // 1. 移动音频本体
        if let Err(err) = move_file_atomic_with_verify(&actual_source, &target_path) {
            // 若此前被环解 staging 过，尝试恢复到 orig_source
            if actual_source != orig_source {
                let _ = move_file_atomic_with_verify(&actual_source, &orig_source);
            }
            errors.push(OrganizeApplyErrorItem {
                song_id,
                source_path: entry.preview.source_path,
                target_path: entry.preview.target_path,
                error: err.to_string(),
            });
            continue;
        }
        moved_pairs.push((orig_source.clone(), target_path.clone()));

        // 2. 成组移动同名 Sidecar 或按需复制目录封面
        let mut sidecar_err: Option<String> = None;
        for sc in &entry.preview.sidecars {
            let sc_src = PathBuf::from(&sc.source_path);
            let sc_dst = PathBuf::from(&sc.target_path);
            match sc.action {
                OrganizeSidecarAction::MoveLyrics | OrganizeSidecarAction::MoveCover => {
                    if let Err(err) = move_file_atomic_with_verify(&sc_src, &sc_dst) {
                        sidecar_err = Some(err.to_string());
                        break;
                    }
                    moved_pairs.push((sc_src, sc_dst));
                    sidecar_path_map.insert(sc.source_path.clone(), sc.target_path.clone());
                }
                OrganizeSidecarAction::CopyDirCover => {
                    if let Err(err) = copy_file_atomic(&sc_src, &sc_dst) {
                        sidecar_err = Some(err.to_string());
                        break;
                    }
                    copied_files.push(sc_dst);
                }
            }
        }

        if let Some(err_msg) = sidecar_err {
            rollback_track_fs_ops(&moved_pairs, &copied_files);
            errors.push(OrganizeApplyErrorItem {
                song_id,
                source_path: entry.preview.source_path,
                target_path: entry.preview.target_path,
                error: err_msg,
            });
            continue;
        }

        // 3. 在事务内同步更新 SQLite（保持 songs.id、audio_hash、评分、歌单、统计完全不断链）
        let now = crate::core::db::now_text();
        let new_lyrics_path = entry
            .lyrics_source_path
            .as_ref()
            .and_then(|old| sidecar_path_map.get(old).cloned())
            .or_else(|| entry.lyrics_source_path.clone());
        let file_stats = LibraryRepository::file_stats(&target_path).ok();

        let db_res: Result<(), MeloError> = async {
            let mut tx = pool
                .begin()
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

            if let Some(stats) = file_stats {
                sqlx::query(
                    "UPDATE songs
                     SET path = ?,
                         relative_path = ?,
                         root_id = ?,
                         lyrics_source_path = ?,
                         file_size = ?,
                         file_mtime = ?,
                         scan_fingerprint = ?,
                         updated_at = ?
                     WHERE id = ?",
                )
                .bind(&entry.preview.target_path)
                .bind(&entry.preview.target_relative)
                .bind(entry.preview.target_root_id)
                .bind(&new_lyrics_path)
                .bind(stats.size)
                .bind(stats.mtime)
                .bind(stats.fingerprint)
                .bind(&now)
                .bind(song_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            } else {
                sqlx::query(
                    "UPDATE songs
                     SET path = ?,
                         relative_path = ?,
                         root_id = ?,
                         lyrics_source_path = ?,
                         updated_at = ?
                     WHERE id = ?",
                )
                .bind(&entry.preview.target_path)
                .bind(&entry.preview.target_relative)
                .bind(entry.preview.target_root_id)
                .bind(&new_lyrics_path)
                .bind(&now)
                .bind(song_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }

            // 同步更新单曲外置封面的 artwork_refs.source_path
            for (old_sc, new_sc) in &sidecar_path_map {
                sqlx::query(
                    "UPDATE artwork_refs SET source_path = ?, updated_at = ? WHERE source_path = ?",
                )
                .bind(new_sc)
                .bind(&now)
                .bind(old_sc)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }

            tx.commit()
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            Ok(())
        }
        .await;

        if let Err(err) = db_res {
            rollback_track_fs_ops(&moved_pairs, &copied_files);
            errors.push(OrganizeApplyErrorItem {
                song_id,
                source_path: entry.preview.source_path,
                target_path: entry.preview.target_path,
                error: err.to_string(),
            });
            continue;
        }

        moved_songs += 1;
        moved_sidecars += entry.preview.sidecars.len();

        if request.prune_empty_dirs
            && let (Some(src_parent), Some(src_root)) =
                (orig_source.parent(), entry.source_root_path.as_ref())
        {
            prune_candidates.push((src_parent.to_path_buf(), src_root.clone()));
        }
    }

    let pruned_empty_dirs = if request.prune_empty_dirs && !prune_candidates.is_empty() {
        prune_empty_source_dirs(&prune_candidates)
    } else {
        0
    };

    Ok(OrganizeApplyResponse {
        plan_hash: plan.plan_hash,
        moved_songs,
        moved_sidecars,
        unchanged_songs,
        skipped_songs,
        failed_songs: errors.len(),
        pruned_empty_dirs,
        errors,
    })
}
