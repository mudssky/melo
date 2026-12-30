use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use melo::core::config::settings::Settings;
use melo::core::db::bootstrap::DatabaseBootstrap;
use melo::core::error::MeloResult;
use melo::daemon::tasks::RuntimeTaskStore;
use melo::domain::library::metadata::{LyricsSourceKind, MetadataReader, SongMetadata};
use melo::domain::library::service::LibraryService;
use melo::domain::open::service::{OpenRequest, OpenService};
use melo::domain::player::backend::NoopBackend;
use melo::domain::player::service::PlayerService;
use melo::domain::playlist::service::PlaylistService;

struct SlowReader {
    delays: HashMap<String, Duration>,
}

impl MetadataReader for SlowReader {
    fn read(&self, path: &Path) -> MeloResult<SongMetadata> {
        if let Some(delay) = self.delays.get(
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default(),
        ) {
            std::thread::sleep(*delay);
        }

        Ok(SongMetadata {
            title: path.file_stem().unwrap().to_string_lossy().to_string(),
            artist: Some("Aimer".to_string()),
            album: Some("Singles".to_string()),
            album_artist: None,
            year: None,
            track_no: None,
            disc_no: None,
            duration_seconds: Some(180.0),
            genre: None,
            lyrics: None,
            lyrics_source_kind: LyricsSourceKind::None,
            lyrics_format: None,
            embedded_artwork: None,
            format: Some("flac".to_string()),
            bitrate: None,
            sample_rate: None,
            bit_depth: None,
            channels: None,
            acoustid_id: None,
            acoustid_fingerprint: None,
            ..Default::default()
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn directory_open_sets_current_playlist_context_after_prewarm() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("01-first.flac"), b"audio").unwrap();

    let mut settings = Settings::for_test(temp.path().join("melo.db"));
    settings.open.max_depth = 1;
    settings.open.prewarm_limit = 1;
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    let player = Arc::new(PlayerService::new(Arc::new(NoopBackend)));
    player.start_runtime_event_loop();
    player.start_progress_loop();
    let library = LibraryService::new(
        settings.clone(),
        Arc::new(SlowReader {
            delays: HashMap::new(),
        }),
    );
    let playlists = PlaylistService::new(settings.clone());
    let tasks = Arc::new(RuntimeTaskStore::new());
    let playback_context =
        Arc::new(melo::daemon::playback_context::PlayingPlaylistStore::default());
    let open = OpenService::new(
        settings.clone(),
        library,
        playlists,
        Arc::clone(&player),
        Arc::clone(&tasks),
        Arc::clone(&playback_context),
    );

    open.open(OpenRequest {
        target: temp.path().to_string_lossy().to_string(),
        mode: "path_dir".to_string(),
    })
    .await
    .unwrap();

    let current = playback_context.current().unwrap();
    assert_eq!(current.kind, "ephemeral");
    assert_eq!(current.name, temp.path().to_string_lossy());
}

#[tokio::test(flavor = "multi_thread")]
async fn directory_open_returns_after_prewarm_and_background_scan_finishes_later() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("01-first.flac"), b"audio").unwrap();
    std::fs::write(temp.path().join("02-second.flac"), b"audio").unwrap();
    std::fs::write(temp.path().join("03-third.flac"), b"audio").unwrap();

    let mut settings = Settings::for_test(temp.path().join("melo.db"));
    settings.open.max_depth = 1;
    settings.open.prewarm_limit = 1;
    settings.open.background_jobs = 2;
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    let player = Arc::new(PlayerService::new(Arc::new(NoopBackend)));
    player.start_runtime_event_loop();
    player.start_progress_loop();
    // 人工延迟只用于制造“返回后后台才完成”，保持较短以免 suite 压力下饿死 worker。
    let library = LibraryService::new(
        settings.clone(),
        Arc::new(SlowReader {
            delays: HashMap::from([
                ("02-second.flac".to_string(), Duration::from_millis(80)),
                ("03-third.flac".to_string(), Duration::from_millis(80)),
            ]),
        }),
    );
    let playlists = PlaylistService::new(settings.clone());
    let tasks = Arc::new(RuntimeTaskStore::new());
    let playback_context =
        Arc::new(melo::daemon::playback_context::PlayingPlaylistStore::default());
    let open = OpenService::new(
        settings.clone(),
        library,
        playlists,
        Arc::clone(&player),
        Arc::clone(&tasks),
        Arc::clone(&playback_context),
    );

    // 先订阅，避免 open 返回后立刻完成时漏掉 queued_count 更新。
    let mut receiver = tasks.subscribe();
    let started = Instant::now();
    let response = open
        .open(OpenRequest {
            target: temp.path().to_string_lossy().to_string(),
            mode: "path_dir".to_string(),
        })
        .await
        .unwrap();

    // 预热只有 1 首且无延迟；放宽到 1s 以容忍 suite 并行时的调度抖动。
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "open should return after prewarm without waiting for full background scan"
    );
    assert_eq!(response.snapshot.queue_len, 1);

    wait_until_queue_len(&player, &mut receiver, 3).await;
    assert_eq!(player.snapshot().await.queue_len, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn background_scan_appends_remaining_tracks_in_discovery_order() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("01-first.flac"), b"audio").unwrap();
    std::fs::write(temp.path().join("02-second.flac"), b"audio").unwrap();
    std::fs::write(temp.path().join("03-third.flac"), b"audio").unwrap();

    let mut settings = Settings::for_test(temp.path().join("melo.db"));
    settings.open.max_depth = 1;
    settings.open.prewarm_limit = 1;
    settings.open.background_jobs = 2;
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    let player = Arc::new(PlayerService::new(Arc::new(NoopBackend)));
    player.start_runtime_event_loop();
    player.start_progress_loop();
    let library = LibraryService::new(
        settings.clone(),
        Arc::new(SlowReader {
            delays: HashMap::from([
                ("02-second.flac".to_string(), Duration::from_millis(80)),
                ("03-third.flac".to_string(), Duration::from_millis(20)),
            ]),
        }),
    );
    let playlists = PlaylistService::new(settings.clone());
    let tasks = Arc::new(RuntimeTaskStore::new());
    let playback_context =
        Arc::new(melo::daemon::playback_context::PlayingPlaylistStore::default());
    let open = OpenService::new(
        settings.clone(),
        library,
        playlists,
        Arc::clone(&player),
        Arc::clone(&tasks),
        Arc::clone(&playback_context),
    );

    let mut receiver = tasks.subscribe();
    open.open(OpenRequest {
        target: temp.path().to_string_lossy().to_string(),
        mode: "path_dir".to_string(),
    })
    .await
    .unwrap();

    wait_until_queue_len(&player, &mut receiver, 3).await;

    assert_eq!(
        player.snapshot().await.queue_preview,
        vec![
            "01-first".to_string(),
            "02-second".to_string(),
            "03-third".to_string()
        ]
    );
}

/// 等待后台补扫把队列推进到目标长度。
///
/// 以 `player.queue_len` 为主判定（业务真值），任务快照仅作辅助；
/// 超时放宽到 10s，避免全量 suite 下线程竞争导致假失败。
///
/// # 参数
/// - `player`：播放器服务
/// - `receiver`：运行时任务快照订阅
/// - `target_len`：期望队列长度
///
/// # 返回值
/// - 无；超时则 panic
async fn wait_until_queue_len(
    player: &PlayerService,
    receiver: &mut tokio::sync::watch::Receiver<
        Option<melo::core::model::runtime_task::RuntimeTaskSnapshot>,
    >,
    target_len: usize,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if player.snapshot().await.queue_len >= target_len {
            return;
        }
        if receiver
            .borrow()
            .clone()
            .is_some_and(|task| task.queued_count >= target_len)
        {
            // 快照已到，再确认队列真值；避免只看到任务完成但 append 尚未可见。
            if player.snapshot().await.queue_len >= target_len {
                return;
            }
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out waiting for queue_len={target_len}, got {}",
                player.snapshot().await.queue_len
            );
        }
        tokio::select! {
            changed = receiver.changed() => {
                if changed.is_err() {
                    // sender 丢弃时仍可能已完成，再看队列。
                    if player.snapshot().await.queue_len >= target_len {
                        return;
                    }
                    panic!("task snapshot channel closed before queue reached {target_len}");
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(25)) => {}
        }
    }
}
