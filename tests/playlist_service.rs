#[tokio::test]
async fn playlist_service_combines_static_and_smart_playlists() {
    let harness = melo::test_support::TestHarness::new().await;
    let playlist_service = harness.playlist_service();

    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;
    harness
        .seed_song("I beg you", "Aimer", "Penny Rain", 2019)
        .await;

    playlist_service
        .create_static("Favorites", None)
        .await
        .unwrap();
    playlist_service.add_songs("Favorites", &[1]).await.unwrap();

    harness
        .write_config(
            r#"
        [playlists.smart.aimer]
        query = 'artist:"Aimer"'
        "#,
        )
        .await;

    let playlists = playlist_service.list_all().await.unwrap();

    assert_eq!(
        playlists
            .iter()
            .find(|playlist| playlist.name == "Favorites")
            .unwrap()
            .kind,
        "static"
    );
    assert_eq!(
        playlists
            .iter()
            .find(|playlist| playlist.name == "aimer")
            .unwrap()
            .kind,
        "smart"
    );

    let preview = playlist_service.preview("aimer").await.unwrap();
    assert_eq!(preview.len(), 2);
}

#[tokio::test]
async fn playlist_service_list_visible_hides_invisible_ephemeral_playlists() {
    let harness = melo::test_support::TestHarness::new().await;
    let playlist_service = harness.playlist_service();

    harness
        .seed_song("Blue Bird", "Ikimono-gakari", "Blue Bird", 2008)
        .await;
    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;

    playlist_service
        .create_static("Favorites", None)
        .await
        .unwrap();
    playlist_service.add_songs("Favorites", &[1]).await.unwrap();
    playlist_service
        .upsert_ephemeral(
            "Visible Dir",
            "path_dir",
            "D:/Music/Visible",
            true,
            None,
            &[1],
        )
        .await
        .unwrap();
    playlist_service
        .upsert_ephemeral(
            "Hidden File",
            "path_file",
            "D:/Music/Hidden.flac",
            false,
            None,
            &[2],
        )
        .await
        .unwrap();

    let playlists = playlist_service.list_visible().await.unwrap();

    assert!(
        playlists
            .iter()
            .any(|playlist| playlist.name == "Favorites" && playlist.kind == "static")
    );
    assert!(
        playlists
            .iter()
            .any(|playlist| playlist.name == "Visible Dir" && playlist.kind == "ephemeral")
    );
    assert!(
        !playlists
            .iter()
            .any(|playlist| playlist.name == "Hidden File")
    );
}

#[tokio::test]
async fn playlist_service_delete_rename_remove_and_load() {
    let harness = melo::test_support::TestHarness::new().await;
    let playlist_service = harness.playlist_service();
    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;
    harness
        .seed_song("I beg you", "Aimer", "Penny Rain", 2019)
        .await;

    let one_path = harness.write_song_file("audio/one.flac").await;
    let two_path = harness.write_song_file("audio/two.flac").await;
    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    sqlx::query("UPDATE songs SET path = ? WHERE id = 1")
        .bind(one_path.to_string_lossy().to_string())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE songs SET path = ? WHERE id = 2")
        .bind(two_path.to_string_lossy().to_string())
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    playlist_service
        .create_static("Favorites", Some("top"))
        .await
        .unwrap();
    playlist_service
        .add_songs("Favorites", &[1, 2])
        .await
        .unwrap();

    let removed = playlist_service
        .remove_songs("Favorites", &[2])
        .await
        .unwrap();
    assert_eq!(removed, 1);
    let preview = playlist_service.preview("Favorites").await.unwrap();
    assert_eq!(preview.len(), 1);
    assert_eq!(preview[0].id, 1);

    playlist_service.rename("Favorites", "Loved").await.unwrap();
    let kind = playlist_service.resolve_kind("Loved").await.unwrap();
    assert_eq!(kind.as_deref(), Some("static"));

    let conflict = playlist_service.create_static("Loved", None).await;
    assert!(matches!(
        conflict,
        Err(melo::core::error::MeloError::Message(message)) if message == "playlist_conflict"
    ));

    // 与 harness 共用同一 settings/db，复用 AppState 中的 noop player。
    let state = melo::daemon::app::AppState::for_test_with_settings(harness.settings.clone()).await;
    let loaded = playlist_service
        .load_to_queue(
            "Loved",
            melo::domain::playlist::service::LoadMode::Replace,
            true,
            &state.player,
        )
        .await
        .unwrap();
    assert_eq!(loaded.count, 1);
    assert!(loaded.played);
    let snapshot = state.player.snapshot().await;
    assert_eq!(snapshot.queue_preview.len(), 1);

    let deleted = playlist_service.delete("Loved").await.unwrap();
    assert_eq!(deleted, 1);
    let missing = playlist_service.delete("Loved").await;
    assert!(matches!(
        missing,
        Err(melo::core::error::MeloError::Message(message)) if message == "playlist_not_found"
    ));
}

#[tokio::test]
async fn playlist_service_sync_smart_materializes_and_is_idempotent() {
    let harness = melo::test_support::TestHarness::new().await;
    let playlist_service = harness
        .playlist_service()
        .with_events(melo::domain::events::EventBus::new());

    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;
    harness
        .seed_song("I beg you", "Aimer", "Penny Rain", 2019)
        .await;
    harness
        .seed_song("Blue Bird", "Ikimono-gakari", "Blue Bird", 2008)
        .await;

    harness
        .write_config(
            r#"
        [playlists.smart.aimer]
        query = 'artist:"Aimer"'
        "#,
        )
        .await;

    let first = playlist_service.sync_smart(Some("aimer")).await.unwrap();
    assert_eq!(first.kind, "smart");
    assert!(!first.noop);
    assert_eq!(first.added, 2);
    assert_eq!(first.removed, 0);
    assert_eq!(first.total, 2);
    assert_eq!(first.message, "synced");

    // 第二次无 diff
    let second = playlist_service.sync_smart(Some("aimer")).await.unwrap();
    assert!(second.noop);
    assert_eq!(second.added, 0);
    assert_eq!(second.removed, 0);
    assert_eq!(second.total, 2);
    assert_eq!(second.message, "unchanged");

    // 静态名拒绝
    playlist_service
        .create_static("Favorites", None)
        .await
        .unwrap();
    let err = playlist_service
        .sync_smart(Some("Favorites"))
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        melo::core::error::MeloError::Message(message) if message == "playlist_not_smart"
    ));
}
