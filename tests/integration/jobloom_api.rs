use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use melo::core::config::settings::{AuthSettings, Settings};
use melo::daemon::app::test_router_with_settings;
use melo::daemon::job_center::derive_jobloom_db_path;
use serde_json::{Value, json};
use tower::ServiceExt;

fn settings_with_auth(token: &str) -> Settings {
    let mut settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-jobloom-auth-{}.db", uuid::Uuid::new_v4())),
    );
    settings.auth = AuthSettings {
        enabled: true,
        token: token.to_string(),
    };
    settings
}

#[test]
fn derive_jobloom_db_path_uses_sibling_for_prod_and_stem_for_tests() {
    let prod = derive_jobloom_db_path(std::path::Path::new("/tmp/melo-data/melo.db"));
    assert_eq!(prod, std::path::PathBuf::from("/tmp/melo-data/jobloom.db"));

    let test_db = derive_jobloom_db_path(std::path::Path::new("/tmp/melo-tests/app-state-123.db"));
    assert_eq!(
        test_db,
        std::path::PathBuf::from("/tmp/melo-tests/app-state-123-jobloom.db")
    );
}

#[tokio::test]
async fn jobloom_console_and_ops_require_auth_and_accept_bearer_or_session_cookie() {
    let app = test_router_with_settings(settings_with_auth("jobloom-secret-token")).await;

    // 1. 匿名访问 /_jobloom/ HTML 与 Ops API 均必须返回 401
    for uri in [
        "/_jobloom/",
        "/_jobloom/api/v1/health",
        "/_jobloom/api/v1/schedules",
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "uri={uri}");
    }

    // 2. Bearer 鉴权后可访问重定向、内嵌 HTML、配置、健康与调度接口
    let redirect = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom")
                .header(header::AUTHORIZATION, "Bearer jobloom-secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(redirect.status(), StatusCode::PERMANENT_REDIRECT);
    assert_eq!(
        redirect
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok()),
        Some("/_jobloom/")
    );

    let html = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/")
                .header(header::AUTHORIZATION, "Bearer jobloom-secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(html.status(), StatusCode::OK);
    let ct = html
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    assert!(ct.contains("text/html"), "content-type={ct}");

    let config_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/jobloom-config.json")
                .header(header::AUTHORIZATION, "Bearer jobloom-secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(config_resp.status(), StatusCode::OK);
    let config_json: Value =
        serde_json::from_slice(&to_bytes(config_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    let perms = config_json["permissions"].as_array().unwrap();
    assert!(perms.iter().any(|v| v == "ops:control"));
    assert!(perms.iter().any(|v| v == "ops:replay"));

    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/api/v1/health")
                .header(header::AUTHORIZATION, "Bearer jobloom-secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health_resp.status(), StatusCode::OK);
    let health_json: Value =
        serde_json::from_slice(&to_bytes(health_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(health_json["service_name"], "melo");
    assert_eq!(health_json["backend_mode"], "sqlite");

    // 3. 未知 JobLoom API 路径必须返回 404，而非被 Melo SPA fallback 吞掉返回 HTML
    let missing = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/api/v1/nonexistent")
                .header(header::AUTHORIZATION, "Bearer jobloom-secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    // 4. 浏览器同源 Cookie 会话（供内嵌 iframe 直接复用）同样可以访问 /_jobloom/api/v1/health
    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/session")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "token": "jobloom-secret-token" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let set_cookie = login
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("should set melo_session cookie");
    let cookie_pair = set_cookie.split(';').next().unwrap();

    let cookie_health = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/api/v1/health")
                .header(header::COOKIE, cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cookie_health.status(), StatusCode::OK);
}

async fn fetch_library_scan_schedule(app: &axum::Router) -> Value {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/api/v1/schedules")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(resp.into_body(), usize::MAX).await.unwrap()).unwrap();
    body["schedules"]
        .as_array()
        .expect("schedules array")
        .iter()
        .find(|item| item["id"] == "library_scan")
        .cloned()
        .expect("library_scan schedule should exist")
}

#[tokio::test]
async fn runtime_config_hot_syncs_library_scan_schedule_and_manual_run_now_succeeds() {
    let settings = Settings::for_test(
        std::env::temp_dir().join(format!("melo-jobloom-sync-{}.db", uuid::Uuid::new_v4())),
    );
    let app = test_router_with_settings(settings).await;

    // 1. 初始 scan_interval_minutes == 0，library_scan 已注册且处于 paused=true
    let sched = fetch_library_scan_schedule(&app).await;
    assert_eq!(sched["id"], "library_scan");
    assert_eq!(sched["paused"], true);

    // 2. 通过 PUT /api/system/runtime-config 开启 15 分钟定时扫描 -> 自动热更新为 900s 且恢复运行
    let update_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/system/runtime-config")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "scan_interval_minutes": 15 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(update_resp.status(), StatusCode::OK);

    let updated_sched = fetch_library_scan_schedule(&app).await;
    assert_eq!(updated_sched["paused"], false);
    assert_eq!(updated_sched["interval_seconds"], 900);

    // 3. 调回 0 分钟 -> 自动暂停
    let disable_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/system/runtime-config")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "scan_interval_minutes": 0 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(disable_resp.status(), StatusCode::OK);

    let paused_sched = fetch_library_scan_schedule(&app).await;
    assert_eq!(paused_sched["paused"], true);

    // 4. 即使处于暂停态，手动点击 Run Now 仍能被受理并产出运行历史
    let run_now_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/_jobloom/api/v1/schedules/library_scan/run")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(run_now_resp.status(), StatusCode::ACCEPTED);
    let accepted: Value = serde_json::from_slice(
        &to_bytes(run_now_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let run_id = accepted["id"]
        .as_str()
        .expect("accepted run id")
        .to_string();

    // 等待异步执行落盘完成（无曲库目录时毫秒级结束）
    let mut settled = None;
    for _ in 0..30 {
        let runs_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_jobloom/api/v1/schedules/library_scan/runs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(runs_resp.status(), StatusCode::OK);
        let runs_json: Value =
            serde_json::from_slice(&to_bytes(runs_resp.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        if let Some(item) = runs_json["runs"]
            .as_array()
            .and_then(|arr| arr.iter().find(|r| r["id"] == run_id))
            && item["status"] == "completed"
        {
            settled = Some(item.clone());
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let settled = settled.expect("manual library_scan run should complete");
    assert_eq!(settled["trigger_source"], "manual");
}

#[tokio::test]
async fn auto_scrape_respects_root_boundary_bumps_urgent_on_play_and_supports_batch_and_reviews() {
    let tmp = tempfile::tempdir().unwrap();
    let disabled_dir = tmp.path().join("organized-archive");
    let enabled_dir = tmp.path().join("new-inbox");
    std::fs::create_dir_all(&disabled_dir).unwrap();
    std::fs::create_dir_all(&enabled_dir).unwrap();
    let disabled_track = disabled_dir.join("ArchiveTrack.mp3");
    let enabled_track = enabled_dir.join("InboxTrack.mp3");
    std::fs::write(&disabled_track, b"fake-audio-archive").unwrap();
    std::fs::write(&enabled_track, b"fake-audio-inbox").unwrap();

    let settings = Settings::for_test(tmp.path().join("melo.db"));
    let state = melo::daemon::app::AppState::for_test_with_settings(settings).await;
    let app = melo::daemon::server::router(state.clone());

    // 1. 注册两个曲库根目录：一个默认关闭自动刮削，一个开启自动刮削
    let r_disabled = state
        .library
        .repository()
        .upsert_library_root(
            &disabled_dir.to_string_lossy(),
            Some("已整理"),
            false,
            true,
            false,
        )
        .await
        .unwrap();
    assert!(!r_disabled.auto_scrape_enabled);

    let r_enabled = state
        .library
        .repository()
        .upsert_library_root(
            &enabled_dir.to_string_lossy(),
            Some("待整理"),
            false,
            true,
            false,
        )
        .await
        .unwrap();
    let r_enabled = state
        .library
        .repository()
        .update_library_root_auto_scrape(r_enabled.id, Some(true), Some(false))
        .await
        .unwrap();
    assert!(r_enabled.auto_scrape_enabled);
    assert!(r_enabled.auto_scrape_imported_after.is_none());

    // 扫描导入两首测试曲目（缺封面、缺歌词、缺年份/流派）
    state
        .scan_manager
        .run_scan_and_wait(
            state.library.clone(),
            None,
            vec![disabled_dir.clone(), enabled_dir.clone()],
            melo::domain::library::scanner::ScanOptions::default(),
        )
        .await
        .unwrap();

    let all_songs = state.library.repository().list_songs().await.unwrap();
    assert_eq!(all_songs.len(), 2);
    let disabled_song = all_songs
        .iter()
        .find(|s| s.title.contains("ArchiveTrack"))
        .unwrap();
    let enabled_song = all_songs
        .iter()
        .find(|s| s.title.contains("InboxTrack"))
        .unwrap();

    // 2. 严格边界：未开启自动刮削的目录，播放时绝不触发自动刮削
    let triggered_disabled =
        melo::daemon::auto_scrape::enqueue_urgent_on_play_if_eligible(&state, disabled_song.id)
            .await
            .unwrap();
    assert!(!triggered_disabled);

    // 3. 定时巡检入队：仅入队开启目录的歌曲，默认优先级 NORMAL (0)
    let enqueued = melo::daemon::auto_scrape::enqueue_eligible_auto_scrape_songs(
        &state.library,
        &state.jobloom,
    )
    .await
    .unwrap();
    assert_eq!(enqueued, 1);

    // 4. 播放已开启目录的歌曲 -> 去重原地提权至 URGENT (100)，不重复建第二条任务
    let triggered_enabled =
        melo::daemon::auto_scrape::enqueue_urgent_on_play_if_eligible(&state, enabled_song.id)
            .await
            .unwrap();
    assert!(triggered_enabled);

    let jobs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/api/v1/jobs?queue=auto_scrape")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(jobs_resp.status(), StatusCode::OK);
    let jobs_json: Value =
        serde_json::from_slice(&to_bytes(jobs_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    let jobs = jobs_json["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0]["priority"], 100);

    // 5. 歌单一键发起 JobLoom Batch Run（先锁定 ArchiveTrack，再把两首都放进歌单验证 skipped_locked=1, total_items=1）
    melo::daemon::auto_scrape::mark_song_manually_locked(
        state.library.settings(),
        disabled_song.id,
    )
    .await
    .unwrap();
    let create_pl = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/playlists")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "name": "待补全歌单" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_pl.status(), StatusCode::OK);
    state
        .playlists
        .add_songs("待补全歌单", &[disabled_song.id, enabled_song.id])
        .await
        .unwrap();

    let batch_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/scrape/batch-run")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "playlist_name": "待补全歌单" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(batch_resp.status(), StatusCode::OK);
    let batch_json: Value =
        serde_json::from_slice(&to_bytes(batch_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(batch_json["code"], 0);
    assert_eq!(batch_json["data"]["total_items"], 1);
    assert_eq!(batch_json["data"]["skipped_locked"], 1);
    let run_id = batch_json["data"]["run_id"].as_str().unwrap();

    let runs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/_jobloom/api/v1/runs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(runs_resp.status(), StatusCode::OK);
    let runs_json: Value =
        serde_json::from_slice(&to_bytes(runs_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert!(
        runs_json["runs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == run_id && r["total_items"] == 1)
    );

    // 6. 单曲状态控制：标记纯音乐 + 查询待复核列表
    let inst_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/scrape/songs/{}/state", enabled_song.id))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "action": "mark_instrumental" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(inst_resp.status(), StatusCode::OK);
    let inst_json: Value =
        serde_json::from_slice(&to_bytes(inst_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(inst_json["data"]["is_instrumental"], true);
    assert_eq!(inst_json["data"]["auto_scrape_status"], "instrumental");

    let reviews_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/scrape/reviews")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reviews_resp.status(), StatusCode::OK);
    let reviews_json: Value = serde_json::from_slice(
        &to_bytes(reviews_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(reviews_json["code"], 0);
    assert_eq!(reviews_json["data"]["total"], 0);
}
