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
