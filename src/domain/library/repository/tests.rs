use super::{LibraryRepository, Settings, SmartQuery, connect};
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::MetadataReader;
use tempfile::tempdir;

#[tokio::test]
async fn pool_shared_per_database_reconnects_after_close() {
    let dir = tempdir().unwrap();
    let a = Settings::for_test(dir.path().join("a.db"));
    let b = Settings::for_test(dir.path().join("b.db"));
    let (p, q) = tokio::join!(connect(&a), connect(&a));
    let (p, q) = (p.unwrap(), q.unwrap());
    let separate = connect(&b).await.unwrap();
    p.close().await;
    assert!(q.is_closed());
    assert!(!separate.is_closed());
    assert!(!connect(&a).await.unwrap().is_closed());
}

#[tokio::test]
async fn paged_search_keeps_substrings_and_order_under_large_queues() {
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("library.db"));
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let pool = connect(&settings).await.unwrap();
    sqlx::query(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<7500)
        INSERT INTO songs(path,title,lyrics,added_at,scanned_at,updated_at)
        SELECT 'music/'||i, '歌曲'||i,'在星空下 SingAlong','0','0','0' FROM n",
    )
    .execute(&pool)
    .await
    .unwrap();
    let repo = LibraryRepository::new(settings);
    let query = SmartQuery::parse("星空下 alo").unwrap();
    let (page, total) = repo.list_songs_page(Some(&query), 50, 7498).await.unwrap();
    assert_eq!(total, 7500);
    assert_eq!(page.len(), 2);
    assert_eq!(page[1].id, 7500);
    assert!(page[0].lyrics.is_none());
    assert_eq!(
        repo.count_by_query(&SmartQuery::parse("星空").unwrap())
            .await
            .unwrap(),
        7500
    );
    let mut ids: Vec<_> = (1..=7500).rev().collect();
    ids.push(7500);
    let queue = repo.queue_items_by_song_ids(&ids).await.unwrap();
    assert_eq!(
        queue.into_iter().map(|i| i.song_id).collect::<Vec<_>>(),
        ids
    );
    assert_eq!(
        repo.song_ids_by_paths(&["music/3".into(), "music/1".into(), "music/3".into()])
            .await
            .unwrap(),
        vec![3, 1, 3]
    );
}

#[tokio::test]
async fn reregistering_preserves_permissions_and_case_sensitive_boundaries() {
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("library.db"));
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let pool = connect(&settings).await.unwrap();
    let repo = LibraryRepository::new(settings);
    let root = repo
        .upsert_library_root("/Music", Some("archive"), true, false, true)
        .await
        .unwrap();
    repo.register_library_root_if_absent("/Music/")
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO songs(path,title,added_at,scanned_at,updated_at)
            VALUES('/music/1','one','0','0','0'),('/Music/2','two','0','0','0')",
    )
    .execute(&pool)
    .await
    .unwrap();
    repo.upsert_library_root("/Music", None, false, false, false)
        .await
        .unwrap();
    let retained = repo.get_library_root(root.id).await.unwrap().unwrap();
    assert!(retained.read_only && !retained.enabled);
    assert_eq!(retained.name.as_deref(), Some("archive"));
    assert_eq!(retained.song_count, 1);
    assert_eq!(repo.list_library_roots().await.unwrap()[0].song_count, 1);
    let fingerprints = repo
        .list_song_fingerprints_under_root(std::path::Path::new("/Music"))
        .await
        .unwrap();
    assert_eq!(fingerprints.len(), 1);
    assert!(fingerprints.contains_key("/Music/2"));
}

#[tokio::test]
async fn stale_sidecars_and_artwork_failure_do_not_commit_wrong_index() {
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("library.db"));
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let pool = connect(&settings).await.unwrap();
    let repo = LibraryRepository::new(settings);
    let song = dir.path().join("song.mp3");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/full_test.mp3"),
        &song,
    )
    .unwrap();
    let mut meta = LoftyMetadataReader.read(&song).unwrap();
    meta.album = Some("Untitled".into());
    meta.album_artist = Some("Artist A".into());
    meta.year = Some(2020);
    let old = LibraryRepository::file_stats(&song).unwrap();
    std::fs::write(song.with_extension("lrc"), "lyrics").unwrap();
    assert!(
        repo.upsert_song_with_fingerprint(&pool, &song, &meta, None, None, old)
            .await
            .is_err()
    );
    let id = repo.upsert_song(&song, &meta, None, None).await.unwrap();
    meta.album_artist = Some("Artist B".into());
    let second = dir.path().join("other.mp3");
    std::fs::copy(&song, &second).unwrap();
    repo.upsert_song(&second, &meta, None, None).await.unwrap();
    assert_eq!(repo.list_albums().await.unwrap().len(), 2);
    let smart = SmartQuery::parse("year:2020..2020").unwrap();
    assert_eq!(repo.count_by_query(&smart).await.unwrap(), 2);
    let before = meta.title.clone();
    meta.title = "changed".into();
    std::fs::write(dir.path().join("cover.jpg"), b"jpeg").unwrap();
    sqlx::query("CREATE TRIGGER fail_cover BEFORE INSERT ON artwork_refs BEGIN SELECT RAISE(ABORT, 'test failure'); END;")
        .execute(&pool).await.unwrap();
    assert!(
        repo.upsert_song(&song, &meta, None, Some(&dir.path().join("cover.jpg")))
            .await
            .is_err()
    );
    assert_eq!(repo.song_by_id(id).await.unwrap().unwrap().title, before);
}

#[tokio::test]
async fn embedded_cover_cache_miss_rebuilds_from_fixture_and_respects_protection() {
    use crate::domain::library::metadata::EmbeddedArtwork;
    use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("library.db"));
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let repo = LibraryRepository::new(settings);
    let path = dir.path().join("fixture.mp3");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/full_test.mp3"),
        &path,
    )
    .unwrap();
    let mut image_bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut image_bytes, image::ImageFormat::Png)
        .unwrap();
    let patch = EmbeddedTagPatch {
        cover: Some(EmbeddedArtwork {
            mime: Some("image/png".into()),
            bytes: image_bytes.into_inner(),
        }),
        ..Default::default()
    };
    let meta = write_embedded_tags_atomic(&path, &patch, false).unwrap();
    let id = repo.upsert_song(&path, &meta, None, None).await.unwrap();
    let cache = dir.path().join("covers");
    let entry = cache.join(
        repo.artwork_for_song(id)
            .await
            .unwrap()
            .unwrap()
            .cache_path
            .unwrap(),
    );
    std::fs::remove_file(&entry).unwrap();
    let full = repo
        .artwork_bytes_for_song(id, "full")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(full.mime, "image/png");
    assert!(entry.is_file());
    std::fs::remove_file(&entry).unwrap();
    repo.upsert_library_root(cache.to_str().unwrap(), None, true, true, false)
        .await
        .unwrap();
    let thumb = repo
        .artwork_bytes_for_song(id, "thumb")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(thumb.mime, "image/webp");
    assert!(!entry.exists());
    assert_eq!(
        std::fs::read_dir(cache).unwrap().count(),
        1,
        "只保留缓存归属标记"
    );
}

#[tokio::test]
async fn config_sync_preserves_unlocked_read_only_across_restarts_and_overrides_memory_config() {
    let dir = tempdir().unwrap();
    let music_dir = dir.path().join("MusicLibrary");
    let loose_dir = dir.path().join("LooseTracks");
    std::fs::create_dir_all(&music_dir).unwrap();
    std::fs::create_dir_all(&loose_dir).unwrap();
    let track_in_root = music_dir.join("song.flac");
    let track_loose = loose_dir.join("loose.flac");
    std::fs::write(&track_in_root, b"flac").unwrap();
    std::fs::write(&track_loose, b"flac").unwrap();

    // 模拟自托管 config.toml：同时配了全局 read_only = true 与主曲库 read_only = true
    let mut settings = Settings::for_test(dir.path().join("melo.db"));
    settings.library.read_only = true;
    settings.library.roots = vec![crate::core::config::settings::LibraryRootConfig {
        path: music_dir.to_string_lossy().into_owned(),
        name: Some("主曲库".to_string()),
        read_only: true,
    }];
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let repo = LibraryRepository::new(settings.clone());

    // 1. 首次启动同步：按 config.toml 种子落为只读
    repo.sync_config_library_roots(&settings.library.roots)
        .await
        .unwrap();
    let roots = repo.list_library_roots().await.unwrap();
    assert_eq!(roots.len(), 1);
    assert!(roots[0].read_only);
    assert!(repo.resolve_path_read_only(&track_in_root).await.unwrap());

    // 2. 用户在 UI 显式「解锁写回」（PATCH -> update_library_root）
    let unlocked = repo
        .update_library_root(roots[0].id, None, None, Some(false), None)
        .await
        .unwrap();
    assert!(!unlocked.read_only);

    // 3. 模拟 daemon 重启再次执行 sync_config_library_roots：绝不覆写回只读！
    repo.sync_config_library_roots(&settings.library.roots)
        .await
        .unwrap();
    let after_restart = repo.get_library_root(roots[0].id).await.unwrap().unwrap();
    assert!(
        !after_restart.read_only,
        "重启后 config.toml 种子同步绝不应覆写用户已解锁的 read_only 状态"
    );

    // 4. 统一只读判定：已解锁目录下的曲目可写（不受内存 config.toml 或全局默认只读二次拦截），
    //    而未归属任何已注册目录的散落文件仍受全局默认只读兜底保护。
    assert!(
        !repo.resolve_path_read_only(&track_in_root).await.unwrap(),
        "SQLite 已解锁目录应放行写入，不被内存 config.toml 二次拦截"
    );
    assert!(
        repo.resolve_path_read_only(&track_loose).await.unwrap(),
        "未归属任何已注册根目录的文件应回落全局默认只读保护"
    );
}

#[tokio::test]
async fn server_runtime_config_persists_overrides_and_resets_to_file() {
    let dir = tempdir().unwrap();
    let mut settings = Settings::for_test(dir.path().join("melo.db"));
    settings.library.read_only = true;
    settings.library.scan_concurrency = 4;
    settings.library.scan_interval_minutes = 0;
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let repo = LibraryRepository::new(settings);

    // 1. 初始全部来自 config_file
    let initial = repo.get_server_runtime_config().await.unwrap();
    assert!(initial.default_read_only);
    assert_eq!(
        initial.default_read_only_source,
        crate::domain::library::repository::ConfigValueSource::ConfigFile
    );
    assert!(!initial.has_runtime_overrides);

    // 2. 在线写入运行态覆盖（热生效、重启持久）
    let updated = repo
        .update_server_runtime_config(
            &crate::domain::library::repository::UpdateServerRuntimeConfigInput {
                reset_to_file: false,
                default_read_only: Some(false),
                scan_on_startup: Some(true),
                scan_interval_minutes: Some(30),
                scan_concurrency: Some(8),
                sidecar_priority: Some(
                    crate::core::config::settings::AssetSourcePriority::EmbeddedFirst,
                ),
            },
        )
        .await
        .unwrap();
    assert!(!updated.default_read_only);
    assert!(updated.scan_on_startup);
    assert_eq!(updated.scan_interval_minutes, 30);
    assert_eq!(updated.scan_concurrency, 8);
    assert_eq!(
        updated.sidecar_priority,
        crate::core::config::settings::AssetSourcePriority::EmbeddedFirst
    );
    assert_eq!(
        updated.default_read_only_source,
        crate::domain::library::repository::ConfigValueSource::Sqlite
    );
    assert!(updated.has_runtime_overrides);

    // 3. reset_to_file = true 清空 SQLite 覆盖，全部回落 config.toml 默认值
    let reset = repo
        .update_server_runtime_config(
            &crate::domain::library::repository::UpdateServerRuntimeConfigInput {
                reset_to_file: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(reset.default_read_only);
    assert!(!reset.scan_on_startup);
    assert_eq!(reset.scan_interval_minutes, 0);
    assert_eq!(reset.scan_concurrency, 4);
    assert!(!reset.has_runtime_overrides);
    assert_eq!(
        reset.default_read_only_source,
        crate::domain::library::repository::ConfigValueSource::ConfigFile
    );
}

#[tokio::test]
async fn search_fts_short_term_escapes_like_wildcards() {
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("melo.db"));
    DatabaseBootstrap::new(&settings)
        .prepare_runtime_database()
        .await
        .unwrap();
    let pool = connect(&settings).await.unwrap();
    for (path, title) in [
        ("music/plain.mp3", "Night Sky"),
        ("music/pct.mp3", "100% Pure"),
        ("music/under.mp3", "lo_fi beat"),
    ] {
        sqlx::query(
            "INSERT INTO songs(path, title, added_at, scanned_at, updated_at)
             VALUES (?, ?, '0', '0', '0')",
        )
        .bind(path)
        .bind(title)
        .execute(&pool)
        .await
        .unwrap();
    }
    let repo = LibraryRepository::new(settings);

    // 短词 `%` 与 `_` 只能命中字面包含对应符号的歌曲，不得退化为全表通配符
    let hit_pct = repo.search_fts("%", 20).await.unwrap();
    assert_eq!(hit_pct.len(), 1);
    assert_eq!(hit_pct[0].title, "100% Pure");

    let hit_under = repo.search_fts("_", 20).await.unwrap();
    assert_eq!(hit_under.len(), 1);
    assert_eq!(hit_under[0].title, "lo_fi beat");
}

#[test]
fn cross_os_path_helpers_handle_windows_unc_and_posix_rules() {
    use std::path::Path;

    assert_eq!(LibraryRepository::normalize_root_path("/"), "/");
    assert_eq!(
        LibraryRepository::normalize_root_path("/srv/music/"),
        "/srv/music"
    );
    assert_eq!(LibraryRepository::normalize_root_path("D:\\"), "D:\\");
    assert_eq!(LibraryRepository::normalize_root_path("D:/"), "D:\\");
    assert_eq!(
        LibraryRepository::normalize_root_path("D:\\Music\\"),
        "D:\\Music"
    );
    assert_eq!(
        LibraryRepository::normalize_root_path("D:/Music/"),
        "D:\\Music"
    );
    assert_eq!(
        LibraryRepository::normalize_root_path("\\\\nas\\media\\Music\\"),
        "\\\\nas\\media\\Music"
    );

    // Windows 盘符与路径大小写不敏感、正反斜杠互通
    assert_eq!(
        LibraryRepository::compute_relative_path(
            Path::new("D:\\Music"),
            Path::new("d:/music/周杰伦/叶惠美/晴天.flac")
        )
        .as_deref(),
        Some("周杰伦/叶惠美/晴天.flac")
    );
    assert_eq!(
        LibraryRepository::compute_relative_path(Path::new("D:\\"), Path::new("d:\\晴天.flac"))
            .as_deref(),
        Some("晴天.flac")
    );
    assert_eq!(
        LibraryRepository::compute_relative_path(
            Path::new("\\\\NAS\\Media\\Music"),
            Path::new("\\\\nas\\media\\music\\Album\\01.flac")
        )
        .as_deref(),
        Some("Album/01.flac")
    );

    // POSIX 保持严格大小写敏感
    assert_eq!(
        LibraryRepository::compute_relative_path(
            Path::new("/Music"),
            Path::new("/Music/周杰伦/晴天.flac")
        )
        .as_deref(),
        Some("周杰伦/晴天.flac")
    );
    assert_eq!(
        LibraryRepository::compute_relative_path(Path::new("/Music"), Path::new("/music/1.flac")),
        None
    );

    // 按目标根风格拼接路径
    assert_eq!(
        LibraryRepository::join_relative_path_str("D:\\MusicLibrary", "周杰伦/叶惠美/晴天.flac"),
        "D:\\MusicLibrary\\周杰伦\\叶惠美\\晴天.flac"
    );
    assert_eq!(
        LibraryRepository::join_relative_path_str("D:\\", "晴天.flac"),
        "D:\\晴天.flac"
    );
    assert_eq!(
        LibraryRepository::join_relative_path_str("\\\\nas\\share\\Music", "周杰伦/晴天.flac"),
        "\\\\nas\\share\\Music\\周杰伦\\晴天.flac"
    );
    assert_eq!(
        LibraryRepository::join_relative_path_str("/srv/music", "周杰伦/叶惠美/晴天.flac"),
        "/srv/music/周杰伦/叶惠美/晴天.flac"
    );
}

#[tokio::test]
async fn cross_os_update_library_root_linux_to_windows_rebinds_all_references() {
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("library.db"));
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let pool = connect(&settings).await.unwrap();
    let repo = LibraryRepository::new(settings);

    let root = repo
        .upsert_library_root("/srv/music", Some("主曲库"), false, true, false)
        .await
        .unwrap();
    let other_root = repo
        .upsert_library_root("/srv/other", Some("其他目录"), false, true, false)
        .await
        .unwrap();

    let album_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (title, source_dir, created_at, updated_at)
         VALUES ('叶惠美', '/srv/music/周杰伦/叶惠美', '0', '0')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // 歌曲 1：带有 root_id + relative_path + 外置歌词
    let song1_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (
             path, title, album_id, lyrics_source_kind, lyrics_source_path,
             root_id, relative_path, added_at, scanned_at, updated_at
         )
         VALUES (
             '/srv/music/周杰伦/叶惠美/晴天.flac', '晴天', ?, 'sidecar',
             '/srv/music/周杰伦/叶惠美/晴天.lrc', ?, '周杰伦/叶惠美/晴天.flac',
             '0', '0', '0'
         )
         RETURNING id",
    )
    .bind(album_id)
    .bind(root.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 歌曲 2：模拟存量缺少 root_id / relative_path 的老记录
    let song2_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (path, title, added_at, scanned_at, updated_at)
         VALUES ('/srv/music/周杰伦/七里香.flac', '七里香', '0', '0', '0')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // 无关根目录歌曲：不得受迁移影响
    let other_song_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (path, title, root_id, relative_path, added_at, scanned_at, updated_at)
         VALUES ('/srv/other/keep.flac', 'Keep', ?, 'keep.flac', '0', '0', '0')
         RETURNING id",
    )
    .bind(other_root.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 外置封面 + 旧机器缩略图缓存
    let sidecar_art_id: i64 = sqlx::query_scalar(
        "INSERT INTO artwork_refs (owner_kind, owner_id, source_kind, source_path, cache_path, updated_at)
         VALUES ('song', ?, 'sidecar', '/srv/music/周杰伦/叶惠美/cover.jpg', '/old-cache/art1.jpg', '0')
         RETURNING id",
    )
    .bind(song1_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 内嵌封面（source_path 为 NULL，但带旧机器 cache_path）
    let embedded_art_id: i64 = sqlx::query_scalar(
        "INSERT INTO artwork_refs (owner_kind, owner_id, source_kind, embedded_song_id, cache_path, updated_at)
         VALUES ('song', ?, 'embedded', ?, '/old-cache/art2.jpg', '0')
         RETURNING id",
    )
    .bind(song2_id)
    .bind(song2_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 专辑封面（带旧机器 cache_path）
    let album_art_id: i64 = sqlx::query_scalar(
        "INSERT INTO artwork_refs (owner_kind, owner_id, source_kind, cache_path, updated_at)
         VALUES ('album', ?, 'embedded', '/old-cache/album1.jpg', '0')
         RETURNING id",
    )
    .bind(album_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 无关根目录歌曲封面缓存（应原样保留）
    let other_art_id: i64 = sqlx::query_scalar(
        "INSERT INTO artwork_refs (owner_kind, owner_id, source_kind, cache_path, updated_at)
         VALUES ('song', ?, 'embedded', '/old-cache/other.jpg', '0')
         RETURNING id",
    )
    .bind(other_song_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 播放会话队列快照
    let session_id: i64 = sqlx::query_scalar(
        "INSERT INTO player_sessions (playback_state, queue_index, position_seconds, updated_at)
         VALUES ('paused', 0, 42.5, '0')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO player_session_items (session_id, position, song_id, path, title)
         VALUES (?, 0, ?, '/srv/music/周杰伦/叶惠美/晴天.flac', '晴天'),
                (?, 1, ?, '/srv/other/keep.flac', 'Keep')",
    )
    .bind(session_id)
    .bind(song1_id)
    .bind(session_id)
    .bind(other_song_id)
    .execute(&pool)
    .await
    .unwrap();

    // 执行 Linux -> Windows 跨系统重绑
    let updated = repo
        .update_library_root(root.id, Some("D:\\MusicLibrary\\"), None, None, None)
        .await
        .unwrap();
    assert_eq!(updated.path, "D:\\MusicLibrary");
    assert_eq!(updated.song_count, 2);

    // 验证歌曲 path、relative_path、lyrics_source_path 与 songs.id 不变
    let (s1_path, s1_rel, s1_lrc): (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT path, relative_path, lyrics_source_path FROM songs WHERE id = ?")
            .bind(song1_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(s1_path, "D:\\MusicLibrary\\周杰伦\\叶惠美\\晴天.flac");
    assert_eq!(s1_rel.as_deref(), Some("周杰伦/叶惠美/晴天.flac"));
    assert_eq!(
        s1_lrc.as_deref(),
        Some("D:\\MusicLibrary\\周杰伦\\叶惠美\\晴天.lrc")
    );

    let (s2_path, s2_root_id, s2_rel): (String, Option<i64>, Option<String>) =
        sqlx::query_as("SELECT path, root_id, relative_path FROM songs WHERE id = ?")
            .bind(song2_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(s2_path, "D:\\MusicLibrary\\周杰伦\\七里香.flac");
    assert_eq!(s2_root_id, Some(root.id));
    assert_eq!(s2_rel.as_deref(), Some("周杰伦/七里香.flac"));

    // 验证外置封面重绑 + 受影响封面 cache_path 全部置空，无关封面保留
    let (sidecar_src, sidecar_cache): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT source_path, cache_path FROM artwork_refs WHERE id = ?")
            .bind(sidecar_art_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        sidecar_src.as_deref(),
        Some("D:\\MusicLibrary\\周杰伦\\叶惠美\\cover.jpg")
    );
    assert_eq!(sidecar_cache, None);

    let embedded_cache: Option<String> =
        sqlx::query_scalar("SELECT cache_path FROM artwork_refs WHERE id = ?")
            .bind(embedded_art_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(embedded_cache, None);

    let album_cache: Option<String> =
        sqlx::query_scalar("SELECT cache_path FROM artwork_refs WHERE id = ?")
            .bind(album_art_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(album_cache, None);

    let other_cache: Option<String> =
        sqlx::query_scalar("SELECT cache_path FROM artwork_refs WHERE id = ?")
            .bind(other_art_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(other_cache.as_deref(), Some("/old-cache/other.jpg"));

    // 验证 albums.source_dir 同步重绑
    let album_dir: Option<String> =
        sqlx::query_scalar("SELECT source_dir FROM albums WHERE id = ?")
            .bind(album_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        album_dir.as_deref(),
        Some("D:\\MusicLibrary\\周杰伦\\叶惠美")
    );

    // 验证播放会话队列快照路径同步重绑
    let session_paths: Vec<(i64, String)> = sqlx::query_as(
        "SELECT song_id, path FROM player_session_items WHERE session_id = ? ORDER BY position ASC",
    )
    .bind(session_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        session_paths,
        vec![
            (
                song1_id,
                "D:\\MusicLibrary\\周杰伦\\叶惠美\\晴天.flac".to_string()
            ),
            (other_song_id, "/srv/other/keep.flac".to_string()),
        ]
    );
}

#[tokio::test]
async fn cross_os_update_library_root_windows_to_linux_handles_backslashes_and_drive_case() {
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("library.db"));
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let pool = connect(&settings).await.unwrap();
    let repo = LibraryRepository::new(settings);

    let root = repo
        .upsert_library_root("D:\\MusicLibrary", Some("Win曲库"), false, true, false)
        .await
        .unwrap();

    // 歌曲 1：标准 Windows 反斜杠 + 小写盘符外置歌词
    let song1_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (
             path, title, lyrics_source_kind, lyrics_source_path,
             root_id, relative_path, added_at, scanned_at, updated_at
         )
         VALUES (
             'D:\\MusicLibrary\\周杰伦\\晴天.flac', '晴天', 'sidecar',
             'd:\\musiclibrary\\周杰伦\\晴天.lrc', ?, '周杰伦/晴天.flac',
             '0', '0', '0'
         )
         RETURNING id",
    )
    .bind(root.id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 歌曲 2：无 root_id / relative_path，且为小写盘符 + 正斜杠混合路径
    let song2_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (path, title, added_at, scanned_at, updated_at)
         VALUES ('d:/musiclibrary/林俊杰/江南.flac', '江南', '0', '0', '0')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // 外置封面使用正反斜杠混合 + 旧 Windows 缓存路径
    let art_id: i64 = sqlx::query_scalar(
        "INSERT INTO artwork_refs (owner_kind, owner_id, source_kind, source_path, cache_path, updated_at)
         VALUES ('song', ?, 'sidecar', 'D:/MusicLibrary/周杰伦/cover.jpg', 'C:\\Users\\demo\\cache\\cover.jpg', '0')
         RETURNING id",
    )
    .bind(song1_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    // 播放会话（含 song_id 命中与按路径前缀兜底两条）
    let session_id: i64 = sqlx::query_scalar(
        "INSERT INTO player_sessions (playback_state, queue_index, position_seconds, updated_at)
         VALUES ('paused', 0, 10.0, '0')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO player_session_items (session_id, position, song_id, path, title)
         VALUES (?, 0, ?, 'd:\\musiclibrary\\周杰伦\\晴天.flac', '晴天'),
                (?, 1, 999999, 'D:\\MusicLibrary\\林俊杰\\江南.flac', '江南')",
    )
    .bind(session_id)
    .bind(song1_id)
    .bind(session_id)
    .execute(&pool)
    .await
    .unwrap();

    // 执行 Windows -> Linux 跨系统重绑
    let updated = repo
        .update_library_root(root.id, Some("/srv/media/music/"), None, None, None)
        .await
        .unwrap();
    assert_eq!(updated.path, "/srv/media/music");
    assert_eq!(updated.song_count, 2);

    let (s1_path, s1_lrc): (String, Option<String>) =
        sqlx::query_as("SELECT path, lyrics_source_path FROM songs WHERE id = ?")
            .bind(song1_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(s1_path, "/srv/media/music/周杰伦/晴天.flac");
    assert_eq!(s1_lrc.as_deref(), Some("/srv/media/music/周杰伦/晴天.lrc"));

    let (s2_path, s2_rel): (String, Option<String>) =
        sqlx::query_as("SELECT path, relative_path FROM songs WHERE id = ?")
            .bind(song2_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(s2_path, "/srv/media/music/林俊杰/江南.flac");
    assert_eq!(s2_rel.as_deref(), Some("林俊杰/江南.flac"));

    let (art_src, art_cache): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT source_path, cache_path FROM artwork_refs WHERE id = ?")
            .bind(art_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        art_src.as_deref(),
        Some("/srv/media/music/周杰伦/cover.jpg")
    );
    assert_eq!(art_cache, None);

    let session_paths: Vec<String> = sqlx::query_scalar(
        "SELECT path FROM player_session_items WHERE session_id = ? ORDER BY position ASC",
    )
    .bind(session_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        session_paths,
        vec![
            "/srv/media/music/周杰伦/晴天.flac".to_string(),
            "/srv/media/music/林俊杰/江南.flac".to_string(),
        ]
    );
}
