use super::*;
use crate::core::config::settings::Settings;
use crate::domain::library::repository::LibraryRepository;
use tempfile::tempdir;

#[test]
fn parse_template_rejects_empty_absolute_traversal_and_unknown_vars() {
    assert!(parse_organize_template("").is_err());
    assert!(parse_organize_template("   ").is_err());
    assert!(parse_organize_template("/{{artist}}/{{title}}").is_err());
    assert!(parse_organize_template("{{artist}}/../{{title}}").is_err());
    assert!(parse_organize_template("{{artist}}/{{unknown_field}}").is_err());
    assert!(parse_organize_template("{{artist/{{title}}").is_err());
    assert!(parse_organize_template("{{artist}}}}/{{title}}").is_err());
    assert!(parse_organize_template("{{title:3}}").is_err());
    assert!(parse_organize_template("{{track_number:0}}").is_err());
}

#[test]
fn render_template_handles_fallbacks_connector_collapse_and_unicode_sanitization() {
    let tpl = parse_organize_template(
        "{{album_artist}}/{{album}}/{{track_number}} - {{title}} [{{year}}]",
    )
    .expect("valid template");

    // 1. 完整字段 + 非法字符清洗 + 保留中日韩原文
    let ctx_full = OrganizeTemplateContext {
        title: "ヒロイン育成計画/恋人たちの:秘密?".to_string(),
        original_stem: "fallback".to_string(),
        artist: Some("HoneyWorks".to_string()),
        album_artist: Some("  ..HoneyWorks*  ".to_string()),
        album: Some("CON".to_string()),
        track_no: Some(3),
        disc_no: Some(1),
        year: Some(2019),
        genre: Some("J-Pop".to_string()),
        format: "flac".to_string(),
        top_dir: Some("Singer".to_string()),
        parent_dir: Some("Singer/HoneyWorks".to_string()),
        playlist: Some("Singer".to_string()),
        ..Default::default()
    };
    let rendered = render_relative_path(&tpl, &ctx_full, "flac");
    assert_eq!(
        rendered.dirs,
        vec!["HoneyWorks_".to_string(), "CON_".to_string()]
    );
    assert_eq!(
        rendered.file_stem,
        "03 - ヒロイン育成計画_恋人たちの_秘密_ [2019]"
    );
    assert_eq!(rendered.extension, "flac");

    // 2. 缺失 track_no、year、album_artist、album 时自动回退并折叠连接符与空括号
    let ctx_missing = OrganizeTemplateContext {
        title: "晴天".to_string(),
        original_stem: "orig".to_string(),
        artist: Some("周杰伦".to_string()),
        album_artist: None,
        album: None,
        track_no: None,
        disc_no: None,
        year: None,
        genre: None,
        format: "mp3".to_string(),
        top_dir: None,
        parent_dir: None,
        playlist: None,
        ..Default::default()
    };
    let rendered_missing = render_relative_path(&tpl, &ctx_missing, "mp3");
    assert_eq!(
        rendered_missing.dirs,
        vec!["周杰伦".to_string(), "Unknown Album".to_string()]
    );
    assert_eq!(rendered_missing.file_stem, "晴天");
    assert_eq!(
        rendered_missing.to_relative_string(None),
        "周杰伦/Unknown Album/晴天.mp3"
    );
}

#[test]
fn render_template_supports_top_dir_parent_dir_and_playlist() {
    let tpl_top = parse_organize_template("{{top_dir}}/{{title}} - {{artist}}").unwrap();
    let ctx = OrganizeTemplateContext {
        title: "雨だれの歌".to_string(),
        original_stem: "old".to_string(),
        artist: Some("水瀬いのり".to_string()),
        top_dir: Some("AnimeSongs".to_string()),
        parent_dir: Some("Vtuber/AZKi/VirtuaREAL".to_string()),
        playlist: Some("AnimeSongs".to_string()),
        ..Default::default()
    };
    assert_eq!(
        render_relative_path(&tpl_top, &ctx, "flac").to_relative_string(None),
        "AnimeSongs/雨だれの歌 - 水瀬いのり.flac"
    );

    let tpl_parent = parse_organize_template("{{parent_dir}}/{{title}}").unwrap();
    assert_eq!(
        render_relative_path(&tpl_parent, &ctx, "flac").to_relative_string(None),
        "Vtuber/AZKi/VirtuaREAL/雨だれの歌.flac"
    );

    // 根目录直放时 top_dir 为空，不应产生前导空目录
    let ctx_root = OrganizeTemplateContext {
        title: "单曲".to_string(),
        artist: None,
        top_dir: None,
        ..Default::default()
    };
    assert_eq!(
        render_relative_path(&tpl_top, &ctx_root, "mp3").to_relative_string(None),
        "单曲 - Unknown Artist.mp3"
    );
}

#[test]
fn sanitize_path_segment_handles_leading_dots_dashes_reserved_and_utf8_truncation() {
    assert_eq!(sanitize_path_segment("...leading.."), "leading");
    assert_eq!(sanitize_path_segment("-flag-name"), "flag-name");
    assert_eq!(sanitize_path_segment("nul"), "nul_");
    assert_eq!(sanitize_path_segment("COM1.txt"), "COM1.txt_");
    assert_eq!(
        sanitize_path_segment("a/b\\c:d*e?f\"g<h>i|j"),
        "a_b_c_d_e_f_g_h_i_j"
    );

    // 超长中文名按 UTF-8 字符边界安全截断，不 panic 且不超过 180 字节
    let long_cjk = "音".repeat(100);
    let truncated = sanitize_path_segment(&long_cjk);
    assert!(truncated.len() <= MAX_SEGMENT_BYTES);
    assert!(truncated.chars().all(|c| c == '音'));
}

#[test]
fn discover_track_sidecars_collects_same_stem_and_protects_shared_dir_cover() {
    let dir = tempdir().unwrap();
    let audio = dir.path().join("cover.flac");
    let other_audio = dir.path().join("other.flac");
    let lrc = dir.path().join("cover.lrc");
    let ttml = dir.path().join("COVER.ttml");
    let shared_cover = dir.path().join("cover.jpg");

    fs::write(&audio, b"a").unwrap();
    fs::write(&other_audio, b"b").unwrap();
    fs::write(&lrc, b"[00:00.00]hi").unwrap();
    fs::write(&ttml, b"<tt/>").unwrap();
    fs::write(&shared_cover, b"img").unwrap();

    // 目录里还有 other.flac，因此 cover.jpg 必须被视为目录共享封面，不得随单曲移走
    let sidecars = discover_track_sidecars(&audio);
    let names: Vec<String> = sidecars
        .iter()
        .map(|(_, p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["COVER.ttml".to_string(), "cover.lrc".to_string()]
    );
}

#[tokio::test]
async fn preview_and_apply_moves_audio_sidecars_respects_read_only_and_disambiguates_conflicts() {
    let temp = tempdir().unwrap();
    let root_dir = temp.path().join("lib");
    let sub_dir = root_dir.join("messy");
    fs::create_dir_all(&sub_dir).unwrap();

    let song1 = sub_dir.join("raw_1.flac");
    let song1_lrc = sub_dir.join("raw_1.lrc");
    let song1_ttml = sub_dir.join("raw_1.ttml");
    let song1_jpg = sub_dir.join("raw_1.jpg");
    let song2 = sub_dir.join("raw_2.flac");
    let dir_cover = sub_dir.join("cover.png");

    fs::write(&song1, b"fake-audio-1").unwrap();
    fs::write(&song1_lrc, b"[00:01.00]hello").unwrap();
    fs::write(&song1_ttml, b"<tt>hello</tt>").unwrap();
    fs::write(&song1_jpg, b"track-cover").unwrap();
    fs::write(&song2, b"fake-audio-2").unwrap();
    fs::write(&dir_cover, b"shared-album-cover").unwrap();

    let db_path = temp.path().join("melo.db");
    let mut settings = Settings::for_test(db_path);
    settings.library.read_only = false;
    crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
        .init()
        .await
        .unwrap();

    let repo = LibraryRepository::new(settings.clone());
    // 先把根目录注册为只读，验证预览可用但 apply 被 403/LibraryReadOnly 阻断
    let root_rec = repo
        .upsert_library_root(
            &root_dir.to_string_lossy(),
            Some("TestLib"),
            true,
            true,
            false,
        )
        .await
        .unwrap();

    let pool = connect(&settings).await.unwrap();
    let now = crate::core::db::now_text();
    let artist_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (name, sort_name, search_name, created_at, updated_at)
         VALUES ('周杰伦', '周杰伦', '周杰伦', ?, ?) RETURNING id",
    )
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .unwrap();
    let album_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (title, album_artist_id, year, source_dir, created_at, updated_at)
         VALUES ('叶惠美', ?, 2003, ?, ?, ?) RETURNING id",
    )
    .bind(artist_id)
    .bind(sub_dir.to_string_lossy().as_ref())
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 两首曲目故意拥有相同 title + artist + album，用于验证自动消歧 ` (2)`
    let s1_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (
            path, relative_path, root_id, audio_hash, title, artist_id, album_id,
            track_no, format, lyrics_source_kind, lyrics_source_path,
            is_favorite, rating, file_size, file_mtime, added_at, scanned_at, updated_at
         ) VALUES (?, 'messy/raw_1.flac', ?, 'hash-1', '晴天', ?, ?, 1, 'flac', 'sidecar', ?, 1, 9, 12, 100, ?, ?, ?)
         RETURNING id",
    )
    .bind(song1.to_string_lossy().as_ref())
    .bind(root_rec.id)
    .bind(artist_id)
    .bind(album_id)
    .bind(song1_lrc.to_string_lossy().as_ref())
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .unwrap();

    let s2_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (
            path, relative_path, root_id, audio_hash, title, artist_id, album_id,
            track_no, format, lyrics_source_kind, is_favorite, rating,
            file_size, file_mtime, added_at, scanned_at, updated_at
         ) VALUES (?, 'messy/raw_2.flac', ?, 'hash-2', '晴天', ?, ?, 1, 'flac', 'none', 0, 7, 12, 100, ?, ?, ?)
         RETURNING id",
    )
    .bind(song2.to_string_lossy().as_ref())
    .bind(root_rec.id)
    .bind(artist_id)
    .bind(album_id)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .unwrap();

    let preview_ro = preview_library_organize(
        &settings,
        &OrganizePreviewRequest {
            template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: true,
            prune_empty_dirs: true,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert!(preview_ro.blocked_by_read_only);
    assert_eq!(preview_ro.read_only_blocked_count, 2);

    // 只读态 apply 必须返回 LibraryReadOnly 且零改动
    let err = apply_library_organize(
        &settings,
        &OrganizeApplyRequest {
            template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: true,
            prune_empty_dirs: true,
            expected_plan_hash: Some(preview_ro.plan_hash.clone()),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, MeloError::LibraryReadOnly));
    assert!(song1.exists());

    // 解锁曲库目录后重新预览并执行
    repo.update_library_root(root_rec.id, None, None, Some(false), None)
        .await
        .unwrap();

    let preview = preview_library_organize(
        &settings,
        &OrganizePreviewRequest {
            template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: true,
            prune_empty_dirs: true,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert!(!preview.blocked_by_read_only);
    assert_eq!(preview.will_move_count, 2);
    assert_eq!(preview.conflict_renamed_count, 1);
    assert_eq!(preview.sidecar_operations_count, 4); // lrc + ttml + jpg + copy cover.png

    // 校验错误 plan_hash 会触发 organize_plan_stale
    let stale_err = apply_library_organize(
        &settings,
        &OrganizeApplyRequest {
            template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: true,
            prune_empty_dirs: true,
            expected_plan_hash: Some("deadbeef".to_string()),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(stale_err.to_string(), "organize_plan_stale");

    // 正确执行
    let applied = apply_library_organize(
        &settings,
        &OrganizeApplyRequest {
            template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: true,
            prune_empty_dirs: true,
            expected_plan_hash: Some(preview.plan_hash.clone()),
        },
    )
    .await
    .unwrap();
    assert_eq!(applied.moved_songs, 2);
    assert_eq!(applied.moved_sidecars, 4);
    assert_eq!(applied.failed_songs, 0);

    let target_dir = root_dir.join("周杰伦").join("叶惠美");
    assert!(target_dir.join("01 - 晴天.flac").is_file());
    assert!(target_dir.join("01 - 晴天.lrc").is_file());
    assert!(target_dir.join("01 - 晴天.ttml").is_file());
    assert!(target_dir.join("01 - 晴天.jpg").is_file());
    assert!(target_dir.join("01 - 晴天 (2).flac").is_file());
    assert!(target_dir.join("cover.png").is_file());
    // 原目录共享封面被安全保留（不曾移走），且因为目录仍含 cover.png 不会被误删
    assert!(dir_cover.is_file());
    assert!(!song1.exists());
    assert!(!song2.exists());

    // 验证 SQLite 状态同步且 audio_hash / is_favorite / rating 不断链
    let row1 = sqlx::query(
        "SELECT path, relative_path, audio_hash, lyrics_source_path, is_favorite, rating
         FROM songs WHERE id = ?",
    )
    .bind(s1_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row1.get::<String, _>("relative_path"),
        "周杰伦/叶惠美/01 - 晴天.flac"
    );
    assert_eq!(row1.get::<String, _>("audio_hash"), "hash-1");
    assert_eq!(row1.get::<i64, _>("is_favorite"), 1);
    assert_eq!(row1.get::<i64, _>("rating"), 9);
    assert_eq!(
        row1.get::<Option<String>, _>("lyrics_source_path")
            .as_deref(),
        Some(target_dir.join("01 - 晴天.lrc").to_string_lossy().as_ref())
    );

    let row2 = sqlx::query("SELECT relative_path, audio_hash FROM songs WHERE id = ?")
        .bind(s2_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        row2.get::<String, _>("relative_path"),
        "周杰伦/叶惠美/01 - 晴天 (2).flac"
    );
    assert_eq!(row2.get::<String, _>("audio_hash"), "hash-2");

    // 幂等校验：再次预览 song1 应为 unchanged
    let preview_again = preview_library_organize(
        &settings,
        &OrganizePreviewRequest {
            template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: Some(vec![s1_id]),
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: false,
            prune_empty_dirs: false,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(preview_again.unchanged_count, 1);
    assert_eq!(preview_again.will_move_count, 0);
}

#[tokio::test]
async fn apply_prunes_empty_dirs_when_enabled_and_preserves_root_and_skip_policy() {
    let temp = tempdir().unwrap();
    let root_dir = temp.path().join("lib");
    let nested = root_dir.join("deep").join("nested");
    fs::create_dir_all(&nested).unwrap();

    let song_a = nested.join("song_a.mp3");
    let occupied = root_dir.join("Artist").join("Title.mp3");
    fs::create_dir_all(occupied.parent().unwrap()).unwrap();
    fs::write(&song_a, b"audio-a").unwrap();
    fs::write(&occupied, b"external-unmanaged-file").unwrap();

    let db_path = temp.path().join("melo.db");
    let mut settings = Settings::for_test(db_path);
    settings.library.read_only = false;
    crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
        .init()
        .await
        .unwrap();

    let repo = LibraryRepository::new(settings.clone());
    let root_rec = repo
        .upsert_library_root(&root_dir.to_string_lossy(), None, false, true, false)
        .await
        .unwrap();

    let pool = connect(&settings).await.unwrap();
    let now = crate::core::db::now_text();
    let artist_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (name, sort_name, search_name, created_at, updated_at)
         VALUES ('Artist', 'Artist', 'Artist', ?, ?) RETURNING id",
    )
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO songs (
            path, relative_path, root_id, audio_hash, title, artist_id,
            format, lyrics_source_kind, file_size, file_mtime, added_at, scanned_at, updated_at
         ) VALUES (?, 'deep/nested/song_a.mp3', ?, 'hash-a', 'Title', ?, 'mp3', 'none', 7, 100, ?, ?, ?)",
    )
    .bind(song_a.to_string_lossy().as_ref())
    .bind(root_rec.id)
    .bind(artist_id)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .execute(&pool)
    .await
    .unwrap();

    // 1. skip 策略遇到磁盘已有同名文件时跳过且不覆盖
    let skip_preview = preview_library_organize(
        &settings,
        &OrganizePreviewRequest {
            template: "{{artist}}/{{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Skip,
            copy_dir_cover: false,
            prune_empty_dirs: true,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(skip_preview.skipped_conflict_count, 1);
    assert_eq!(skip_preview.will_move_count, 0);

    // 2. suffix 策略自动消歧为 `Title (2).mp3`，同时清理空目录 deep/nested 和 deep，但保留 root_dir
    let applied = apply_library_organize(
        &settings,
        &OrganizeApplyRequest {
            template: "{{artist}}/{{title}}".to_string(),
            rules: Vec::new(),
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: false,
            prune_empty_dirs: true,
            expected_plan_hash: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(applied.moved_songs, 1);
    assert_eq!(applied.pruned_empty_dirs, 2);
    assert!(root_dir.is_dir());
    assert!(!nested.exists());
    assert!(!root_dir.join("deep").exists());
    assert_eq!(fs::read(&occupied).unwrap(), b"external-unmanaged-file");
    assert_eq!(
        fs::read(root_dir.join("Artist").join("Title (2).mp3")).unwrap(),
        b"audio-a"
    );
}

#[tokio::test]
async fn organize_supports_grouping_custom_fields_and_ordered_conditional_rules() {
    // 1. 纯模板渲染：支持多级 {{grouping}} 与 {{field.<key>}}
    let tpl =
        parse_organize_template("{{grouping}}/{{field.vtubername}}/{{title}} [{{bpm}}]").unwrap();
    let mut cf = BTreeMap::new();
    cf.insert("vtubername".to_string(), "AZKi".to_string());
    let ctx = OrganizeTemplateContext {
        title: "ハートビート".to_string(),
        grouping: Some("Vtuber/Hololive".to_string()),
        bpm: Some(158),
        custom_fields: cf,
        ..Default::default()
    };
    assert_eq!(
        render_relative_path(&tpl, &ctx, "flac").to_relative_string(None),
        "Vtuber/Hololive/AZKi/ハートビート [158].flac"
    );

    // 2. 有序条件路径规则：同时命中 Vtuber 与 AnimeSongs 时，按首条命中规则决定物理目录
    let temp = tempdir().unwrap();
    let root_dir = temp.path().join("lib");
    fs::create_dir_all(&root_dir).unwrap();
    let song_vtb = root_dir.join("vtb.flac");
    let song_anime = root_dir.join("anime.flac");
    fs::write(&song_vtb, b"vtb-audio").unwrap();
    fs::write(&song_anime, b"anime-audio").unwrap();

    let mut settings = Settings::for_test(temp.path().join("melo.db"));
    settings.library.read_only = false;
    crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
        .init()
        .await
        .unwrap();

    let repo = LibraryRepository::new(settings.clone());
    let root_rec = repo
        .upsert_library_root(&root_dir.to_string_lossy(), None, false, true, false)
        .await
        .unwrap();
    let pool = connect(&settings).await.unwrap();
    let now = crate::core::db::now_text();

    let id_vtb: i64 = sqlx::query_scalar(
        "INSERT INTO songs (path, relative_path, root_id, title, format, lyrics_source_kind, file_size, file_mtime, added_at, scanned_at, updated_at)
         VALUES (?, 'vtb.flac', ?, 'ハートビート', 'flac', 'none', 9, 100, ?, ?, ?) RETURNING id",
    )
    .bind(song_vtb.to_string_lossy().as_ref())
    .bind(root_rec.id)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .unwrap();
    let id_anime: i64 = sqlx::query_scalar(
        "INSERT INTO songs (path, relative_path, root_id, title, format, lyrics_source_kind, file_size, file_mtime, added_at, scanned_at, updated_at)
         VALUES (?, 'anime.flac', ?, '雨だれの歌', 'flac', 'none', 11, 100, ?, ?, ?) RETURNING id",
    )
    .bind(song_anime.to_string_lossy().as_ref())
    .bind(root_rec.id)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .fetch_one(&pool)
    .await
    .unwrap();

    // vtb 同时拥有 Vtuber/AZKi 与 AnimeSongs 标签，验证规则 1 优先于规则 2
    crate::domain::library::tags::set_song_tags(
        &settings,
        id_vtb,
        &["Vtuber/AZKi".to_string(), "AnimeSongs".to_string()],
    )
    .await
    .unwrap();
    let mut vtb_fields = BTreeMap::new();
    vtb_fields.insert("vtubername".to_string(), "AZKi".to_string());
    crate::domain::library::tags::set_song_custom_fields(&settings, id_vtb, &vtb_fields)
        .await
        .unwrap();

    crate::domain::library::tags::set_song_tags(&settings, id_anime, &["AnimeSongs".to_string()])
        .await
        .unwrap();

    let preview = preview_library_organize(
        &settings,
        &OrganizePreviewRequest {
            template: "Album/{{title}}".to_string(),
            rules: vec![
                OrganizePathRule {
                    query: "tag:Vtuber".to_string(),
                    template: "Vtuber/{{field.vtubername}}/{{title}}".to_string(),
                },
                OrganizePathRule {
                    query: "tag:AnimeSongs".to_string(),
                    template: "AnimeSongs/{{title}}".to_string(),
                },
            ],
            root_id: Some(root_rec.id),
            song_ids: None,
            target_root_id: None,
            conflict_policy: OrganizeConflictPolicy::Suffix,
            copy_dir_cover: false,
            prune_empty_dirs: false,
            limit: None,
        },
    )
    .await
    .unwrap();

    let item_vtb = preview.items.iter().find(|i| i.song_id == id_vtb).unwrap();
    let item_anime = preview
        .items
        .iter()
        .find(|i| i.song_id == id_anime)
        .unwrap();
    assert_eq!(item_vtb.target_relative, "Vtuber/AZKi/ハートビート.flac");
    assert!(
        item_vtb
            .reason
            .as_deref()
            .unwrap_or("")
            .contains("命中条件规则 #1")
    );
    assert_eq!(item_anime.target_relative, "AnimeSongs/雨だれの歌.flac");
    assert!(
        item_anime
            .reason
            .as_deref()
            .unwrap_or("")
            .contains("命中条件规则 #2")
    );
}
