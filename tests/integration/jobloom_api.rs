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
