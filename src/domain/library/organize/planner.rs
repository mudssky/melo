//! 曲库整理 Sidecar 发现、曲目加载、条件规则匹配、冲突消歧与预览计划计算。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sqlx::Row;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::assets::{
    SIDECAR_COVER_EXTENSIONS, SIDECAR_DIR_COVER_NAMES, SIDECAR_LYRICS_EXTENSIONS,
    SidecarCoverScope, find_cover_match,
};
use crate::domain::library::repository::{LibraryRepository, LibraryRootRecord};

use super::template::{
    OrganizeTemplateContext, ParsedTemplate, RenderedRelativePath, extract_dir_context,
    parse_organize_template, render_relative_path,
};
use super::types::{
    OrganizeConflictPolicy, OrganizeItemStatus, OrganizePathRule, OrganizePreviewItem,
    OrganizePreviewRequest, OrganizePreviewResponse, OrganizeSidecarAction, OrganizeSidecarPlan,
};

/// 预览返回的最大明细条目默认上限。
const DEFAULT_PREVIEW_LIMIT: usize = 5_000;

/// 常见音频文件扩展名集合（用于判断目录内是否存在其他音频，避免误移目录共享封面）。
const AUDIO_EXTENSIONS: [&str; 12] = [
    "mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "aiff", "aif", "wma", "ape", "wv",
];

/// 发现与音频文件同目录下、与该单曲主干名匹配的全部 Sidecar（歌词与单曲专属封面）。
///
/// 保护规则：
/// - 跳过符号链接与暂存文件；
/// - 若目录中存在多首音频文件，且某张图片属于目录共享封面命名（如 `cover.jpg`、`folder.png`），
///   绝不将其视作单曲专属 Sidecar 移走，避免破坏同目录其余曲目的封面引用。
///
/// # 参数
/// - `audio_path`：源音频绝对路径
///
/// # 返回值
/// - `Vec<(OrganizeSidecarAction, PathBuf, String)>`：按路径排序的 `(操作类型, 源路径, 原扩展名)`
pub fn discover_track_sidecars(audio_path: &Path) -> Vec<(OrganizeSidecarAction, PathBuf, String)> {
    let Some(dir) = audio_path.parent() else {
        return Vec::new();
    };
    let Some(audio_stem) = audio_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let audio_stem_lower = audio_stem.to_lowercase();

    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut regular_files = Vec::new();
    let mut other_audio_count = 0usize;

    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let path = entry.path();
        if path == audio_path {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.contains(".melo-tmp") || name.contains(".melo-org-") {
            continue;
        }
        let Some(ext_orig) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let ext_lower = ext_orig.to_ascii_lowercase();
        if AUDIO_EXTENSIONS.contains(&ext_lower.as_str()) {
            other_audio_count += 1;
            continue;
        }
        let Some(lower_stem) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_lowercase)
        else {
            continue;
        };
        regular_files.push((path, lower_stem, ext_orig, ext_lower));
    }

    let mut out = Vec::new();
    for (path, lower_stem, ext_orig, ext_lower) in regular_files {
        if lower_stem != audio_stem_lower {
            continue;
        }
        if SIDECAR_LYRICS_EXTENSIONS.contains(&ext_lower.as_str()) {
            out.push((OrganizeSidecarAction::MoveLyrics, path, ext_orig));
        } else if SIDECAR_COVER_EXTENSIONS.contains(&ext_lower.as_str()) {
            // 目录存在其他音频且文件名为目录级共享封面名时，严禁按单曲移走
            if other_audio_count > 0 && SIDECAR_DIR_COVER_NAMES.contains(&lower_stem.as_str()) {
                continue;
            }
            out.push((OrganizeSidecarAction::MoveCover, path, ext_orig));
        }
    }

    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// 内部规划用的单曲数据库记录。
struct SongOrganizeRow {
    id: i64,
    path: String,
    relative_path: Option<String>,
    root_id: Option<i64>,
    title: String,
    artist: Option<String>,
    album_artist: Option<String>,
    album: Option<String>,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    year: Option<i64>,
    genre: Option<String>,
    format: Option<String>,
    grouping: Option<String>,
    language: Option<String>,
    bpm: Option<i64>,
    lyrics_source_path: Option<String>,
    playlist: Option<String>,
    multi_playlist_count: usize,
    primary_tag: Option<String>,
    custom_fields: BTreeMap<String, String>,
}

/// 单首曲目内部执行计划。
pub(super) struct PlannedSongMove {
    pub(super) preview: OrganizePreviewItem,
    pub(super) source_root_path: Option<PathBuf>,
    pub(super) lyrics_source_path: Option<String>,
}

/// 完整的内部整理计划（预览与执行共用同一计算路径，确保预览与执行 100% 一致）。
pub(super) struct ComputedOrganizePlan {
    pub(super) template: String,
    pub(super) plan_hash: String,
    pub(super) total_songs: usize,
    pub(super) will_move_count: usize,
    pub(super) conflict_renamed_count: usize,
    pub(super) unchanged_count: usize,
    pub(super) read_only_blocked_count: usize,
    pub(super) skipped_conflict_count: usize,
    pub(super) skipped_missing_count: usize,
    pub(super) skipped_no_root_count: usize,
    pub(super) sidecar_operations_count: usize,
    pub(super) blocked_by_read_only: bool,
    pub(super) entries: Vec<PlannedSongMove>,
}

/// 加载待整理曲目列表及其归属歌单信息。
async fn load_organize_songs(
    settings: &Settings,
    root_id: Option<i64>,
    song_ids: Option<&[i64]>,
) -> MeloResult<Vec<SongOrganizeRow>> {
    let pool = connect(settings).await?;

    let rows = sqlx::query(
        "SELECT
            s.id,
            s.path,
            s.relative_path,
            s.root_id,
            s.title,
            ar.name AS artist_name,
            al.title AS album_title,
            COALESCE(s.year, al.year) AS effective_year,
            aar.name AS album_artist_name,
            s.track_no,
            s.disc_no,
            s.genre,
            s.format,
            s.grouping,
            s.language,
            s.bpm,
            s.lyrics_source_path
         FROM songs s
         LEFT JOIN artists ar ON ar.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN artists aar ON aar.id = al.album_artist_id
         ORDER BY s.id ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let song_id_filter: Option<HashSet<i64>> = song_ids
        .filter(|ids| !ids.is_empty())
        .map(|ids| ids.iter().copied().collect());

    // 查询每首歌归属的可见静态/智能歌单（按名称排序保证确定性）
    let playlist_rows = sqlx::query(
        "SELECT pe.song_id, p.name
         FROM playlist_entries pe
         INNER JOIN playlists p ON p.id = pe.playlist_id
         WHERE p.visible = 1
         ORDER BY p.name ASC, pe.song_id ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut song_playlists: HashMap<i64, Vec<String>> = HashMap::new();
    for prow in playlist_rows {
        let sid: i64 = prow
            .try_get("song_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let name: String = prow
            .try_get("name")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let list = song_playlists.entry(sid).or_default();
        if !list.contains(&name) {
            list.push(name);
        }
    }

    // 批量预加载歌曲自定义标签与自定义 KV 字段（供 {{tag}} 与 {{field.<key>}} 模板变量使用）
    let mut candidate_ids = Vec::new();
    for row in &rows {
        let id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(filter) = &song_id_filter
            && !filter.contains(&id)
        {
            continue;
        }
        let song_root_id: Option<i64> = row
            .try_get("root_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(expected_root) = root_id
            && song_root_id != Some(expected_root)
        {
            continue;
        }
        candidate_ids.push(id);
    }
    let mut song_tags_map =
        crate::domain::library::tags::load_song_tags_map(settings, &candidate_ids).await?;
    let mut song_fields_map =
        crate::domain::library::tags::load_song_custom_fields_map(settings, &candidate_ids).await?;

    let mut out = Vec::new();
    for row in rows {
        let id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(filter) = &song_id_filter
            && !filter.contains(&id)
        {
            continue;
        }
        let song_root_id: Option<i64> = row
            .try_get("root_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(expected_root) = root_id
            && song_root_id != Some(expected_root)
        {
            continue;
        }
        let playlists = song_playlists.remove(&id).unwrap_or_default();
        let multi_playlist_count = playlists.len();
        let primary_playlist = playlists.into_iter().next();
        let primary_tag = song_tags_map.remove(&id).and_then(|v| v.into_iter().next());
        let custom_fields = song_fields_map.remove(&id).unwrap_or_default();

        out.push(SongOrganizeRow {
            id,
            path: row
                .try_get("path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            relative_path: row
                .try_get("relative_path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            root_id: song_root_id,
            title: row
                .try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            artist: row
                .try_get("artist_name")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            album_artist: row
                .try_get("album_artist_name")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            album: row
                .try_get("album_title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            track_no: row
                .try_get("track_no")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            disc_no: row
                .try_get("disc_no")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            year: row
                .try_get("effective_year")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            genre: row
                .try_get("genre")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            format: row
                .try_get("format")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            grouping: row
                .try_get("grouping")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            language: row
                .try_get("language")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            bpm: row
                .try_get("bpm")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            lyrics_source_path: row
                .try_get("lyrics_source_path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            playlist: primary_playlist,
            multi_playlist_count,
            primary_tag,
            custom_fields,
        });
    }

    Ok(out)
}

/// 按 ID 或路径最长前缀解析歌曲所属的已注册曲库根目录。
fn resolve_song_root<'a>(
    song: &SongOrganizeRow,
    roots: &'a [LibraryRootRecord],
) -> Option<&'a LibraryRootRecord> {
    if let Some(rid) = song.root_id
        && let Some(found) = roots.iter().find(|r| r.id == rid)
    {
        return Some(found);
    }
    let song_path = Path::new(&song.path);
    let mut best: Option<(&LibraryRootRecord, usize)> = None;
    for root in roots {
        let root_path = Path::new(&root.path);
        if song_path.starts_with(root_path) {
            let score = root.path.len();
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((root, score));
            }
        }
    }
    best.map(|(r, _)| r)
}

/// 路径比较键（小写折叠，避免跨平台/SMB 大小写冲突）。
pub(super) fn fold_path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// 检查目标目录是否已经存在目录共享封面（`cover/folder/front/album/art`）。
fn dir_has_shared_cover(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(ext) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        else {
            continue;
        };
        if !SIDECAR_COVER_EXTENSIONS.contains(&ext.as_str()) {
            continue;
        }
        let Some(stem) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_lowercase())
        else {
            continue;
        };
        if SIDECAR_DIR_COVER_NAMES.contains(&stem.as_str()) {
            return true;
        }
    }
    false
}

/// 计算完整整理计划（纯只读操作，供 `preview` 与 `apply` 共享）。
#[allow(clippy::too_many_arguments)]
pub(super) async fn compute_organize_plan(
    settings: &Settings,
    template_raw: &str,
    rules: &[OrganizePathRule],
    root_id: Option<i64>,
    song_ids: Option<&[i64]>,
    target_root_id: Option<i64>,
    conflict_policy: OrganizeConflictPolicy,
    copy_dir_cover: bool,
) -> MeloResult<ComputedOrganizePlan> {
    let parsed = parse_organize_template(template_raw)?;

    // 预解析并评估有序条件路径规则（按首条命中决定物理目录落点）
    let mut compiled_rules: Vec<(usize, String, ParsedTemplate, HashSet<i64>)> =
        Vec::with_capacity(rules.len());
    if !rules.is_empty() {
        let pool = connect(settings).await?;
        for (idx, rule) in rules.iter().enumerate() {
            let rule_tpl = parse_organize_template(&rule.template)?;
            let smart =
                crate::domain::playlist::query::SmartQuery::parse(&rule.query).map_err(|e| {
                    MeloError::Message(format!(
                        "invalid_template: rule #{} query error: {e}",
                        idx + 1
                    ))
                })?;
            let (where_sql, params) = crate::domain::library::query::build_song_search_sql(&smart);
            let sql = format!(
                "SELECT songs.id FROM songs LEFT JOIN artists ON artists.id = songs.artist_id \
                 LEFT JOIN albums ON albums.id = songs.album_id WHERE {where_sql}"
            );
            let mut stmt = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql));
            for p in params {
                stmt = stmt.bind(p);
            }
            let matched: HashSet<i64> = stmt
                .fetch_all(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .into_iter()
                .collect();
            compiled_rules.push((idx + 1, rule.query.trim().to_string(), rule_tpl, matched));
        }
    }

    let repo = LibraryRepository::new(settings.clone());
    let roots = repo.list_library_roots().await?;

    let explicit_target_root: Option<&LibraryRootRecord> = if let Some(tid) = target_root_id {
        let Some(found) = roots.iter().find(|r| r.id == tid) else {
            return Err(MeloError::Message(format!("library_root_not_found:{tid}")));
        };
        Some(found)
    } else {
        None
    };

    if let Some(rid) = root_id
        && !roots.iter().any(|r| r.id == rid)
    {
        return Err(MeloError::Message(format!("library_root_not_found:{rid}")));
    }

    let songs = load_organize_songs(settings, root_id, song_ids).await?;

    // 第一阶段：收集每首曲目的源/目标根、原始渲染路径、存在性与只读保护状态
    struct DraftEntry {
        song: SongOrganizeRow,
        source_path: PathBuf,
        source_root: Option<LibraryRootRecord>,
        target_root: Option<LibraryRootRecord>,
        source_relative: String,
        rendered: Option<RenderedRelativePath>,
        initial_status: Option<OrganizeItemStatus>,
        reason: Option<String>,
        sidecars: Vec<(OrganizeSidecarAction, PathBuf, String)>,
        dir_cover_source: Option<PathBuf>,
    }

    let mut drafts = Vec::with_capacity(songs.len());
    let mut movable_source_keys: HashSet<String> = HashSet::new();
    let mut occupied_exact: HashSet<PathBuf> = HashSet::new();
    let mut occupied_lower: HashSet<String> = HashSet::new();

    // 若指定了目标根目录，先校验目标根本身是否只读（复用于阻断判定）
    let target_root_ro = if let Some(tr) = explicit_target_root {
        repo.resolve_path_read_only(Path::new(&tr.path)).await?
    } else {
        false
    };

    for song in songs {
        let source_path = PathBuf::from(&song.path);
        let source_root = resolve_song_root(&song, &roots).cloned();
        let target_root = explicit_target_root
            .cloned()
            .or_else(|| source_root.clone());

        let source_relative = song.relative_path.clone().unwrap_or_else(|| {
            source_root
                .as_ref()
                .and_then(|r| {
                    LibraryRepository::compute_relative_path(Path::new(&r.path), &source_path)
                })
                .unwrap_or_else(|| song.path.clone())
        });

        let Some(troot) = target_root.clone() else {
            occupied_exact.insert(source_path.clone());
            occupied_lower.insert(fold_path_key(&source_path));
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: None,
                source_relative,
                rendered: None,
                initial_status: Some(OrganizeItemStatus::SkippedNoRoot),
                reason: Some("歌曲未归属任何已注册曲库根目录，请指定目标根目录".to_string()),
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        };

        if !source_path.is_file() {
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: Some(troot),
                source_relative,
                rendered: None,
                initial_status: Some(OrganizeItemStatus::SkippedMissing),
                reason: Some("磁盘源音频文件不存在，无法移动".to_string()),
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        }

        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let orig_stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let (top_dir, parent_dir) = extract_dir_context(Some(&source_relative));
        let ctx = OrganizeTemplateContext {
            title: song.title.clone(),
            original_stem: orig_stem,
            artist: song.artist.clone(),
            album_artist: song.album_artist.clone(),
            album: song.album.clone(),
            track_no: song.track_no,
            disc_no: song.disc_no,
            year: song.year,
            genre: song.genre.clone(),
            format: song
                .format
                .clone()
                .filter(|f| !f.trim().is_empty())
                .unwrap_or_else(|| ext.to_ascii_lowercase()),
            top_dir,
            parent_dir,
            playlist: song.playlist.clone(),
            grouping: song.grouping.clone(),
            language: song.language.clone(),
            bpm: song.bpm,
            primary_tag: song.primary_tag.clone(),
            custom_fields: song.custom_fields.clone(),
        };

        let matched_rule = compiled_rules
            .iter()
            .find(|(_, _, _, ids)| ids.contains(&song.id));
        let active_tpl = matched_rule.map(|(_, _, tpl, _)| tpl).unwrap_or(&parsed);
        let rule_hint = matched_rule.map(|(no, q, _, _)| format!("命中条件规则 #{no}（{q}）"));

        let rendered = render_relative_path(active_tpl, &ctx, &ext);
        let desired_target = rendered.to_target_path(Path::new(&troot.path), None);

        // 幂等判定：路径完全一致时直接 unchanged（即使只读也无需移动）
        if desired_target == source_path {
            occupied_exact.insert(source_path.clone());
            occupied_lower.insert(fold_path_key(&source_path));
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: Some(troot),
                source_relative,
                rendered: Some(rendered),
                initial_status: Some(OrganizeItemStatus::Unchanged),
                reason: None,
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        }

        // 只读双重校验：源路径或目标路径任一受只读保护则阻断
        let src_ro = repo.resolve_path_read_only(&source_path).await?;
        let dst_ro = if target_root_ro {
            true
        } else {
            repo.resolve_path_read_only(&desired_target).await?
        };
        if src_ro || dst_ro {
            occupied_exact.insert(source_path.clone());
            occupied_lower.insert(fold_path_key(&source_path));
            let reason = if src_ro && dst_ro {
                "源目录与目标目录均处于只读保护状态，请先在「目录与后台扫描」解锁写回"
            } else if src_ro {
                "源目录处于只读保护状态，请先在「目录与后台扫描」解锁写回"
            } else {
                "目标目录处于只读保护状态，请先在「目录与后台扫描」解锁写回"
            };
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: Some(troot),
                source_relative,
                rendered: Some(rendered),
                initial_status: Some(OrganizeItemStatus::SkippedReadOnly),
                reason: Some(reason.to_string()),
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        }

        let sidecars = discover_track_sidecars(&source_path);
        let dir_cover_source = if copy_dir_cover {
            find_cover_match(&source_path)
                .filter(|m| m.scope == SidecarCoverScope::Directory)
                .map(|m| m.path)
        } else {
            None
        };

        movable_source_keys.insert(fold_path_key(&source_path));
        for (_, sc_path, _) in &sidecars {
            movable_source_keys.insert(fold_path_key(sc_path));
        }

        let multi_hint =
            if song.multi_playlist_count > 1 && active_tpl.normalized.contains("playlist") {
                Some(format!(
                    "该曲属于 {} 个歌单，已按主歌单「{}」规划",
                    song.multi_playlist_count,
                    song.playlist.as_deref().unwrap_or("Unassigned")
                ))
            } else {
                None
            };
        let combined_hint = match (rule_hint, multi_hint) {
            (Some(a), Some(b)) => Some(format!("{a}；{b}")),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        drafts.push(DraftEntry {
            song,
            source_path,
            source_root,
            target_root: Some(troot),
            source_relative,
            rendered: Some(rendered),
            initial_status: None,
            reason: combined_hint,
            sidecars,
            dir_cover_source,
        });
    }

    // 第二阶段：确定性分配最终目标路径并做冲突消歧与 Sidecar 目标计算
    let mut entries = Vec::with_capacity(drafts.len());
    let mut planned_dir_cover_dirs: HashSet<PathBuf> = HashSet::new();
    let mut will_move_count = 0usize;
    let mut conflict_renamed_count = 0usize;
    let mut unchanged_count = 0usize;
    let mut read_only_blocked_count = 0usize;
    let mut skipped_conflict_count = 0usize;
    let mut skipped_missing_count = 0usize;
    let mut skipped_no_root_count = 0usize;
    let mut sidecar_operations_count = 0usize;

    for draft in drafts {
        if let Some(fixed_status) = draft.initial_status {
            match fixed_status {
                OrganizeItemStatus::Unchanged => unchanged_count += 1,
                OrganizeItemStatus::SkippedReadOnly => read_only_blocked_count += 1,
                OrganizeItemStatus::SkippedMissing => skipped_missing_count += 1,
                OrganizeItemStatus::SkippedNoRoot => skipped_no_root_count += 1,
                _ => {}
            }
            let (target_path, target_relative) = match (&draft.target_root, &draft.rendered) {
                (Some(troot), Some(rendered)) => (
                    rendered
                        .to_target_path(Path::new(&troot.path), None)
                        .to_string_lossy()
                        .into_owned(),
                    rendered.to_relative_string(None),
                ),
                _ => (draft.song.path.clone(), draft.source_relative.clone()),
            };
            entries.push(PlannedSongMove {
                preview: OrganizePreviewItem {
                    song_id: draft.song.id,
                    title: draft.song.title,
                    artist: draft.song.artist,
                    album: draft.song.album,
                    source_path: draft.song.path,
                    target_path,
                    source_relative: draft.source_relative,
                    target_relative,
                    source_root_id: draft.source_root.as_ref().map(|r| r.id),
                    target_root_id: draft.target_root.as_ref().map(|r| r.id),
                    status: fixed_status,
                    reason: draft.reason,
                    sidecars: Vec::new(),
                },
                source_root_path: draft.source_root.map(|r| PathBuf::from(r.path)),
                lyrics_source_path: draft.song.lyrics_source_path,
            });
            continue;
        }

        let troot = draft
            .target_root
            .expect("movable entry must have target root");
        let rendered = draft
            .rendered
            .expect("movable entry must have rendered path");
        let troot_path = PathBuf::from(&troot.path);
        let source_lower = fold_path_key(&draft.source_path);

        let is_path_taken = |candidate: &Path,
                             occupied_exact: &HashSet<PathBuf>,
                             occupied_lower: &HashSet<String>|
         -> bool {
            let cand_lower = fold_path_key(candidate);
            // 同批次其他条目已占用该目标路径
            if occupied_exact.contains(candidate) || occupied_lower.contains(&cand_lower) {
                return true;
            }
            // 允许当前歌曲自身仅大小写变化的重命名（如 song.flac -> Song.flac）
            if cand_lower == source_lower {
                return false;
            }
            // 目标已在磁盘存在且不是本批将要腾空的源文件
            if candidate.exists() && !movable_source_keys.contains(&cand_lower) {
                return true;
            }
            false
        };

        let mut chosen_stem = rendered.file_stem.clone();
        let mut chosen_path = rendered.to_target_path(&troot_path, None);
        let mut status = OrganizeItemStatus::Move;
        let mut reason = draft.reason;

        if is_path_taken(&chosen_path, &occupied_exact, &occupied_lower) {
            match conflict_policy {
                OrganizeConflictPolicy::Skip => {
                    status = OrganizeItemStatus::SkippedConflict;
                    reason = Some("目标路径已存在重名文件，已按冲突策略跳过".to_string());
                    skipped_conflict_count += 1;
                    // 本曲不移动，因此其源路径仍保持占用，避免后续曲目撞过来
                    occupied_exact.insert(draft.source_path.clone());
                    occupied_lower.insert(source_lower);
                    entries.push(PlannedSongMove {
                        preview: OrganizePreviewItem {
                            song_id: draft.song.id,
                            title: draft.song.title,
                            artist: draft.song.artist,
                            album: draft.song.album,
                            source_path: draft.song.path,
                            target_path: chosen_path.to_string_lossy().into_owned(),
                            source_relative: draft.source_relative,
                            target_relative: rendered.to_relative_string(None),
                            source_root_id: draft.source_root.as_ref().map(|r| r.id),
                            target_root_id: Some(troot.id),
                            status,
                            reason,
                            sidecars: Vec::new(),
                        },
                        source_root_path: draft.source_root.map(|r| PathBuf::from(r.path)),
                        lyrics_source_path: draft.song.lyrics_source_path,
                    });
                    continue;
                }
                OrganizeConflictPolicy::Suffix => {
                    let mut seq = 2usize;
                    loop {
                        let candidate_stem = format!("{} ({seq})", rendered.file_stem);
                        let candidate_path =
                            rendered.to_target_path(&troot_path, Some(&candidate_stem));
                        if !is_path_taken(&candidate_path, &occupied_exact, &occupied_lower) {
                            chosen_stem = candidate_stem;
                            chosen_path = candidate_path;
                            status = OrganizeItemStatus::ConflictRenamed;
                            reason = Some(format!(
                                "目标重名冲突，已自动消歧为序号 ({seq}){}",
                                reason
                                    .as_deref()
                                    .map(|r| format!("；{r}"))
                                    .unwrap_or_default()
                            ));
                            break;
                        }
                        seq += 1;
                    }
                }
            }
        }

        occupied_exact.insert(chosen_path.clone());
        occupied_lower.insert(fold_path_key(&chosen_path));

        // 规划联动 Sidecar 目标路径
        let mut sidecar_plans = Vec::new();
        let target_parent = chosen_path.parent().unwrap_or(&troot_path);
        for (action, sc_src, sc_ext) in &draft.sidecars {
            let sc_dst = target_parent.join(format!("{chosen_stem}.{sc_ext}"));
            if sc_dst == *sc_src {
                continue;
            }
            let sc_dst_lower = fold_path_key(&sc_dst);
            let sc_src_lower = fold_path_key(sc_src);
            let sc_conflict = occupied_exact.contains(&sc_dst)
                || occupied_lower.contains(&sc_dst_lower)
                || (sc_dst_lower != sc_src_lower
                    && sc_dst.exists()
                    && !movable_source_keys.contains(&sc_dst_lower));
            if sc_conflict {
                continue;
            }
            occupied_exact.insert(sc_dst.clone());
            occupied_lower.insert(sc_dst_lower);
            sidecar_plans.push(OrganizeSidecarPlan {
                action: *action,
                source_path: sc_src.to_string_lossy().into_owned(),
                target_path: sc_dst.to_string_lossy().into_owned(),
            });
        }

        // 可选：目录共享封面按需复制到目标目录（原目录封面不动）
        if let Some(dir_cover) = draft.dir_cover_source {
            let same_dir = draft.source_path.parent() == Some(target_parent);
            if !same_dir
                && !planned_dir_cover_dirs.contains(target_parent)
                && !dir_has_shared_cover(target_parent)
                && let Some(file_name) = dir_cover.file_name()
            {
                let dst_cover = target_parent.join(file_name);
                if !dst_cover.exists() {
                    planned_dir_cover_dirs.insert(target_parent.to_path_buf());
                    sidecar_plans.push(OrganizeSidecarPlan {
                        action: OrganizeSidecarAction::CopyDirCover,
                        source_path: dir_cover.to_string_lossy().into_owned(),
                        target_path: dst_cover.to_string_lossy().into_owned(),
                    });
                }
            }
        }

        will_move_count += 1;
        if status == OrganizeItemStatus::ConflictRenamed {
            conflict_renamed_count += 1;
        }
        sidecar_operations_count += sidecar_plans.len();

        entries.push(PlannedSongMove {
            preview: OrganizePreviewItem {
                song_id: draft.song.id,
                title: draft.song.title,
                artist: draft.song.artist,
                album: draft.song.album,
                source_path: draft.song.path,
                target_path: chosen_path.to_string_lossy().into_owned(),
                source_relative: draft.source_relative,
                target_relative: rendered.to_relative_string(Some(&chosen_stem)),
                source_root_id: draft.source_root.as_ref().map(|r| r.id),
                target_root_id: Some(troot.id),
                status,
                reason,
                sidecars: sidecar_plans,
            },
            source_root_path: draft.source_root.map(|r| PathBuf::from(r.path)),
            lyrics_source_path: draft.song.lyrics_source_path,
        });
    }

    let plan_hash = compute_plan_hash(&parsed.normalized, &entries);
    let blocked_by_read_only = read_only_blocked_count > 0 || target_root_ro;

    Ok(ComputedOrganizePlan {
        template: parsed.normalized,
        plan_hash,
        total_songs: entries.len(),
        will_move_count,
        conflict_renamed_count,
        unchanged_count,
        read_only_blocked_count,
        skipped_conflict_count,
        skipped_missing_count,
        skipped_no_root_count,
        sidecar_operations_count,
        blocked_by_read_only,
        entries,
    })
}

/// 为当前计划计算确定性 SHA-256 摘要（覆盖所有待移动条目与只读阻断态）。
fn compute_plan_hash(template: &str, entries: &[PlannedSongMove]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(template.as_bytes());
    hasher.update(b"\n");
    for entry in entries {
        let item = &entry.preview;
        if !matches!(
            item.status,
            OrganizeItemStatus::Move
                | OrganizeItemStatus::ConflictRenamed
                | OrganizeItemStatus::SkippedReadOnly
        ) {
            continue;
        }
        hasher.update(item.song_id.to_string().as_bytes());
        hasher.update(b"|");
        hasher.update(item.source_path.as_bytes());
        hasher.update(b"->");
        hasher.update(item.target_path.as_bytes());
        hasher.update(b"\n");
        for sc in &item.sidecars {
            hasher.update(sc.source_path.as_bytes());
            hasher.update(b"=>");
            hasher.update(sc.target_path.as_bytes());
            hasher.update(b"\n");
        }
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// 预览按模板整理曲库路径的变更 Diff（严格只读，不改动任何磁盘文件与数据库）。
///
/// # 参数
/// - `settings`：全局配置
/// - `request`：预览请求参数
///
/// # 返回值
/// - `MeloResult<OrganizePreviewResponse>`：汇总统计、校验摘要与逐条 Diff 列表
pub async fn preview_library_organize(
    settings: &Settings,
    request: &OrganizePreviewRequest,
) -> MeloResult<OrganizePreviewResponse> {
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

    let limit = request.limit.unwrap_or(DEFAULT_PREVIEW_LIMIT).max(1);
    let truncated = plan.entries.len() > limit;
    let items: Vec<OrganizePreviewItem> = plan
        .entries
        .into_iter()
        .take(limit)
        .map(|e| e.preview)
        .collect();

    Ok(OrganizePreviewResponse {
        template: plan.template,
        plan_hash: plan.plan_hash,
        total_songs: plan.total_songs,
        will_move_count: plan.will_move_count,
        conflict_renamed_count: plan.conflict_renamed_count,
        unchanged_count: plan.unchanged_count,
        read_only_blocked_count: plan.read_only_blocked_count,
        skipped_conflict_count: plan.skipped_conflict_count,
        skipped_missing_count: plan.skipped_missing_count,
        skipped_no_root_count: plan.skipped_no_root_count,
        sidecar_operations_count: plan.sidecar_operations_count,
        blocked_by_read_only: plan.blocked_by_read_only,
        truncated,
        items,
    })
}
