use super::{
    ListeningStatsService, RecordPlayEventInput, StatsTimeRange, UpsertDeviceInput,
    classify_play_event,
};
use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::core::db::connection::connect;

async fn setup_test_db() -> (tempfile::TempDir, Settings, ListeningStatsService) {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut settings = Settings::default();
    settings.database.path =
        camino::Utf8PathBuf::from_path_buf(dir.path().join("melo.db")).expect("utf8 path");
    DatabaseBootstrap::new(&settings)
        .init()
        .await
        .expect("db init");
    let service = ListeningStatsService::new(settings.clone());
    (dir, settings, service)
}

async fn seed_song(
    settings: &Settings,
    title: &str,
    artist: &str,
    audio_hash: Option<&str>,
) -> i64 {
    let pool = connect(settings).await.expect("pool");
    let now = "2026-01-01T00:00:00Z";
    let artist_id: i64 = sqlx::query_scalar(
        "INSERT INTO artists (name, search_name, created_at, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT(name) DO UPDATE SET name = excluded.name
         RETURNING id",
    )
    .bind(artist)
    .bind(artist.to_lowercase())
    .bind(now)
    .bind(now)
    .fetch_one(&pool)
    .await
    .expect("artist");

    let album_id: i64 = sqlx::query_scalar(
        "INSERT INTO albums (title, album_artist_id, created_at, updated_at) VALUES (?, ?, ?, ?) RETURNING id",
    )
    .bind(format!("{title} Album"))
    .bind(artist_id)
    .bind(now)
    .bind(now)
    .fetch_one(&pool)
    .await
    .expect("album");

    sqlx::query_scalar(
        "INSERT INTO songs (
            title, artist_id, album_id, duration_seconds, path, file_size, file_mtime, audio_hash, added_at, scanned_at, updated_at
         )
         VALUES (?, ?, ?, 200.0, ?, 1024, 1700000000, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(title)
    .bind(artist_id)
    .bind(album_id)
    .bind(format!("/music/{title}.flac"))
    .bind(audio_hash)
    .bind(now)
    .bind(now)
    .bind(now)
    .fetch_one(&pool)
    .await
    .expect("song")
}

#[test]
fn classify_play_event_handles_effective_completed_and_skipped() {
    let skipped = classify_play_event(8.0, Some(200.0), false);
    assert!(!skipped.effective_play);
    assert!(!skipped.completed);
    assert!(skipped.skipped);

    let effective_half = classify_play_event(45.0, Some(200.0), false);
    assert!(effective_half.effective_play);
    assert!(!effective_half.completed);
    assert!(!effective_half.skipped);

    let short_song_half = classify_play_event(22.0, Some(40.0), false);
    assert!(short_song_half.effective_play);
    assert!(!short_song_half.completed);

    let completed = classify_play_event(198.0, Some(200.0), true);
    assert!(completed.effective_play);
    assert!(completed.completed);
    assert!(!completed.skipped);
}

#[tokio::test]
async fn song_stats_tracks_plays_completed_device_nickname_and_audio_hash_continuity() {
    let (_dir, settings, service) = setup_test_db().await;
    let song_v1 = seed_song(&settings, "晴天", "周杰伦", Some("hash-qingtian")).await;

    // 1. 一次 8 秒快速跳过（不计入有效播放，但计入 skip_count 与总收听秒数）
    service
        .record_play_event(RecordPlayEventInput {
            event_id: None,
            client_event_id: None,
            song_id: song_v1,
            context_kind: Some("playlist".to_string()),
            context_key: Some("playlist:通勤歌单".to_string()),
            context_label: Some("歌单 · 通勤歌单".to_string()),
            device_id: Some("dev-mac".to_string()),
            device_default_name: Some("Chrome · macOS".to_string()),
            client_kind: Some("web".to_string()),
            platform: Some("macOS".to_string()),
            user_agent: None,
            output_target: Some("browser".to_string()),
            stream_quality: Some("balanced".to_string()),
            started_at: Some("2026-12-20T08:00:00Z".to_string()),
            ended_at: Some("2026-12-20T08:00:08Z".to_string()),
            listened_seconds: 8.0,
            track_duration_seconds: Some(200.0),
            naturally_ended: false,
        })
        .await
        .expect("record skip");

    // 2. 一次 45 秒有效播放（非完整听完）
    service
        .record_play_event(RecordPlayEventInput {
            event_id: None,
            client_event_id: None,
            song_id: song_v1,
            context_kind: Some("playlist".to_string()),
            context_key: Some("playlist:通勤歌单".to_string()),
            context_label: Some("歌单 · 通勤歌单".to_string()),
            device_id: Some("dev-mac".to_string()),
            device_default_name: Some("Chrome · macOS".to_string()),
            client_kind: Some("web".to_string()),
            platform: Some("macOS".to_string()),
            user_agent: None,
            output_target: Some("browser".to_string()),
            stream_quality: Some("balanced".to_string()),
            started_at: Some("2026-12-21T09:00:00Z".to_string()),
            ended_at: Some("2026-12-21T09:00:45Z".to_string()),
            listened_seconds: 45.0,
            track_duration_seconds: Some(200.0),
            naturally_ended: false,
        })
        .await
        .expect("record effective");

    // 3. 模拟 15 秒首次心跳落库（尚未达有效门槛）→ 45 秒心跳升级为有效播放 → 200 秒自然播完原地更新为完整听完（绝不重复计次）
    let first_heartbeat = service
        .record_play_event(RecordPlayEventInput {
            event_id: None,
            client_event_id: None,
            song_id: song_v1,
            context_kind: Some("album".to_string()),
            context_key: Some("album:1".to_string()),
            context_label: Some("专辑 · 叶惠美".to_string()),
            device_id: Some("dev-win".to_string()),
            device_default_name: Some("Edge · Windows".to_string()),
            client_kind: Some("web".to_string()),
            platform: Some("Windows".to_string()),
            user_agent: None,
            output_target: Some("browser".to_string()),
            stream_quality: Some("high".to_string()),
            started_at: Some("2026-12-28T10:00:00Z".to_string()),
            ended_at: Some("2026-12-28T10:00:15Z".to_string()),
            listened_seconds: 15.0,
            track_duration_seconds: Some(200.0),
            naturally_ended: false,
        })
        .await
        .expect("record first heartbeat");
    assert!(!first_heartbeat.effective_play);
    assert!(!first_heartbeat.completed);
    assert!(!first_heartbeat.skipped);

    let mid_heartbeat = service
        .record_play_event(RecordPlayEventInput {
            event_id: Some(first_heartbeat.id),
            client_event_id: None,
            song_id: song_v1,
            context_kind: Some("album".to_string()),
            context_key: Some("album:1".to_string()),
            context_label: Some("专辑 · 叶惠美".to_string()),
            device_id: Some("dev-win".to_string()),
            device_default_name: Some("Edge · Windows".to_string()),
            client_kind: Some("web".to_string()),
            platform: Some("Windows".to_string()),
            user_agent: None,
            output_target: Some("browser".to_string()),
            stream_quality: Some("high".to_string()),
            started_at: Some("2026-12-28T10:00:00Z".to_string()),
            ended_at: Some("2026-12-28T10:00:45Z".to_string()),
            listened_seconds: 45.0,
            track_duration_seconds: Some(200.0),
            naturally_ended: false,
        })
        .await
        .expect("record mid heartbeat");
    assert_eq!(mid_heartbeat.id, first_heartbeat.id);
    assert!(mid_heartbeat.effective_play);
    assert!(!mid_heartbeat.completed);

    let finalized = service
        .record_play_event(RecordPlayEventInput {
            event_id: Some(first_heartbeat.id),
            client_event_id: None,
            song_id: song_v1,
            context_kind: Some("album".to_string()),
            context_key: Some("album:1".to_string()),
            context_label: Some("专辑 · 叶惠美".to_string()),
            device_id: Some("dev-win".to_string()),
            device_default_name: Some("Edge · Windows".to_string()),
            client_kind: Some("web".to_string()),
            platform: Some("Windows".to_string()),
            user_agent: None,
            output_target: Some("browser".to_string()),
            stream_quality: Some("high".to_string()),
            started_at: Some("2026-12-28T10:00:00Z".to_string()),
            ended_at: Some("2026-12-28T10:03:20Z".to_string()),
            listened_seconds: 200.0,
            track_duration_seconds: Some(200.0),
            naturally_ended: true,
        })
        .await
        .expect("finalize checkpoint");
    assert_eq!(finalized.id, first_heartbeat.id);
    assert!(finalized.completed);

    // 给 dev-mac 起昵称，历史记录中的展示名应自动同步为新昵称
    let renamed = service
        .upsert_device(UpsertDeviceInput {
            device_id: "dev-mac".to_string(),
            nickname: Some("书房 MacBook".to_string()),
            default_name: None,
            client_kind: None,
            platform: None,
            user_agent: None,
        })
        .await
        .expect("rename device");
    assert_eq!(renamed.display_name, "书房 MacBook");

    let stats = service
        .get_song_stats(song_v1, 20)
        .await
        .expect("song stats");
    assert_eq!(stats.total_plays, 2);
    assert_eq!(stats.completed_plays, 1);
    assert_eq!(stats.skip_count, 1);
    assert!((stats.total_listened_seconds - 253.0).abs() < 0.01);
    assert_eq!(stats.first_played_device.as_deref(), Some("书房 MacBook"));
    assert_eq!(stats.last_played_device.as_deref(), Some("Edge · Windows"));
    assert_eq!(stats.last_played_context.as_deref(), Some("专辑 · 叶惠美"));
    assert_eq!(stats.events.len(), 3);
    assert!(stats.days_since_first_play.unwrap_or(0) >= 1);

    // 模拟搬家后重新入库（新 song_id，但相同 audio_hash），足迹应无缝延续
    let song_v2 = seed_song(&settings, "晴天-迁移版", "周杰伦", Some("hash-qingtian")).await;
    let moved_stats = service
        .get_song_stats(song_v2, 20)
        .await
        .expect("moved song stats");
    assert_eq!(moved_stats.total_plays, 2);
    assert_eq!(moved_stats.completed_plays, 1);

    // 验证歌单探索度与全局总览
    let song_unheard = seed_song(&settings, "七里香", "周杰伦", Some("hash-qilixiang")).await;
    let ctx = service
        .get_context_stats("playlist", "playlist:通勤歌单", &[song_v1, song_unheard])
        .await
        .expect("context stats");
    assert_eq!(ctx.total_tracks, 2);
    assert_eq!(ctx.heard_tracks, 1);
    assert_eq!(ctx.context_plays, 1);
    assert_eq!(ctx.total_plays, 2);
    assert_eq!(ctx.top_tracks.len(), 1);

    let overview = service
        .get_overview_stats(StatsTimeRange::All, 20)
        .await
        .expect("overview");
    assert_eq!(overview.total_plays, 2);
    assert_eq!(overview.completed_plays, 1);
    assert_eq!(overview.devices.len(), 2);

    let devices = service.list_devices().await.expect("list devices");
    assert_eq!(devices.len(), 2);
    assert!(service.delete_device("dev-win").await.expect("delete"));
    assert_eq!(service.list_devices().await.expect("after delete").len(), 1);
}
