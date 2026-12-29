use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use camino::Utf8PathBuf;
use tempfile::tempdir;
use tower::ServiceExt;

use crate::core::config::settings::Settings;
use crate::daemon::app::test_router_with_settings;

#[tokio::test]
async fn external_web_dist_dir_serves_assets_spa_fallback_and_protects_api_404() {
    let dir = tempdir().unwrap();
    let web_dir = dir.path().join("dist");
    std::fs::create_dir_all(web_dir.join("assets")).unwrap();
    std::fs::write(
        web_dir.join("index.html"),
        "<html><body>melo-spa</body></html>",
    )
    .unwrap();
    std::fs::write(web_dir.join("assets/app-abc123.js"), "console.log('ok')").unwrap();

    let mut settings = Settings::for_test(dir.path().join("melo.db"));
    settings.daemon.web_dist_dir = Some(Utf8PathBuf::from_path_buf(web_dir).unwrap());
    let app = test_router_with_settings(settings).await;

    // 根路径返回 index.html 且禁用缓存
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-cache");

    // /assets/* 返回长缓存 immutable
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/app-abc123.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );

    // SPA 深链接回退 index.html
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/library/albums/42")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // 未知 /api/* 绝不回退 index.html，必须返回 404
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/does-not-exist")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn cookie_auth_session_fs_browse_and_health_work_for_selfhost() {
    let dir = tempdir().unwrap();
    let allowed_dir = dir.path().join("music-mount");
    let child_dir = allowed_dir.join("Lossless");
    std::fs::create_dir_all(&child_dir).unwrap();
    std::fs::write(child_dir.join("sample.flac"), b"dummy").unwrap();

    let mut settings = Settings::for_test(dir.path().join("melo.db"));
    settings.auth.enabled = true;
    settings.auth.token = "super-secret-selfhost-token".to_string();
    settings.library.browse_allowed_roots = vec![allowed_dir.to_string_lossy().into_owned()];
    let app = test_router_with_settings(settings).await;

    // 1. /api/health 保持免鉴权且包含 db_ok & scanning 字段
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // 2. 未登录访问 /api/library/roots 返回 401
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/roots")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 3. 错误 token 换 Cookie 被拒
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/session")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"token":"wrong-token"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 4. 正确 token 换取 HttpOnly Cookie，随后凭 Cookie 访问受保护目录浏览接口成功
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/session")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-forwarded-proto", "https")
                .body(Body::from(r#"{"token":"super-secret-selfhost-token"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let set_cookie = resp.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.contains("melo_session="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("Secure"));
    assert!(!set_cookie.contains("super-secret-selfhost-token"));
    let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

    // 携带 Cookie 浏览白名单顶层目录成功
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/fs/browse")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // 白名单外目录与路径穿越必须被拒绝 (403)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/fs/browse?path=/etc")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/system/fs/browse?path=/tmp/../etc")
                .header(header::COOKIE, &cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn logout_revokes_server_session_even_if_cookie_is_replayed() {
    let dir = tempdir().unwrap();
    let mut settings = Settings::for_test(dir.path().join("logout.db"));
    settings.auth.enabled = true;
    settings.auth.token = "correct".into();
    let app = test_router_with_settings(settings).await;
    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/session")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"token":"correct"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let cookie = login.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let logout = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/auth/session")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::OK);
    let replay = app
        .oneshot(
            Request::builder()
                .uri("/api/player/status")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
}
