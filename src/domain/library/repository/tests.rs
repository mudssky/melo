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
