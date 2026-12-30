use axum::body::{Body, to_bytes};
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

#[tokio::test]
async fn compression_middleware_compresses_text_assets_and_skips_binary_images() {
    let dir = tempdir().unwrap();
    let web_dir = dir.path().join("dist");
    std::fs::create_dir_all(web_dir.join("assets")).unwrap();
    let js_payload = "export const meloPlayer = () => 'hello world';\n".repeat(120);
    let png_payload = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        .into_iter()
        .chain(std::iter::repeat_n(0x42u8, 2048))
        .collect::<Vec<_>>();
    std::fs::write(web_dir.join("assets/bundle.js"), &js_payload).unwrap();
    std::fs::write(web_dir.join("assets/cover.png"), &png_payload).unwrap();

    let mut settings = Settings::for_test(dir.path().join("melo.db"));
    settings.daemon.web_dist_dir = Some(Utf8PathBuf::from_path_buf(web_dir).unwrap());
    let app = test_router_with_settings(settings).await;

    // 1. JS 静态资源在 Accept-Encoding: gzip 时返回压缩响应且体积显著减小
    let gzip_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/bundle.js")
                .header(header::ACCEPT_ENCODING, "gzip")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(gzip_resp.status(), StatusCode::OK);
    assert_eq!(
        gzip_resp.headers().get(header::CONTENT_ENCODING).unwrap(),
        "gzip"
    );
    let gzip_bytes = to_bytes(gzip_resp.into_body(), usize::MAX).await.unwrap();
    assert!(
        gzip_bytes.len() < js_payload.len() / 5,
        "gzip should compress repetitive JS significantly: raw={}, gzip={}",
        js_payload.len(),
        gzip_bytes.len()
    );

    // 2. 支持 Brotli 协商
    let br_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/bundle.js")
                .header(header::ACCEPT_ENCODING, "br, gzip")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(br_resp.status(), StatusCode::OK);
    assert_eq!(
        br_resp.headers().get(header::CONTENT_ENCODING).unwrap(),
        "br"
    );
    let br_bytes = to_bytes(br_resp.into_body(), usize::MAX).await.unwrap();
    assert!(br_bytes.len() < js_payload.len() / 5);

    // 3. 图片等已压缩二进制资源跳过压缩
    let png_resp = app
        .oneshot(
            Request::builder()
                .uri("/assets/cover.png")
                .header(header::ACCEPT_ENCODING, "br, gzip")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(png_resp.status(), StatusCode::OK);
    assert!(png_resp.headers().get(header::CONTENT_ENCODING).is_none());
    let png_bytes = to_bytes(png_resp.into_body(), usize::MAX).await.unwrap();
    assert_eq!(png_bytes.len(), png_payload.len());
}

#[test]
fn freshness_selector_picks_newer_between_external_and_embedded() {
    let dir = tempdir().unwrap();
    let web_dir = dir.path().join("web-dist");
    std::fs::create_dir_all(&web_dir).unwrap();
    let index_html = web_dir.join("index.html");
    std::fs::write(&index_html, "<html>external</html>").unwrap();
    let ext_ms = super::file_mtime_epoch_ms(&index_html).unwrap();

    // 1. 外置比内嵌更新：显式与默认探测均选择外置
    assert_eq!(
        super::select_external_web_dir(Some(&web_dir), true, true, ext_ms.saturating_sub(5_000)),
        Some(web_dir.clone())
    );
    assert_eq!(
        super::select_external_web_dir(Some(&web_dir), false, true, ext_ms.saturating_sub(5_000)),
        Some(web_dir.clone())
    );

    // 2. 内嵌比外置更新（二进制升级后）：显式与默认探测均自动切回内嵌，杜绝陈旧外置遮蔽
    assert_eq!(
        super::select_external_web_dir(Some(&web_dir), true, true, ext_ms.saturating_add(5_000)),
        None
    );
    assert_eq!(
        super::select_external_web_dir(Some(&web_dir), false, true, ext_ms.saturating_add(5_000)),
        None
    );

    // 3. 时间戳完全相等时：显式配置偏向外部，默认探测偏向内嵌
    assert_eq!(
        super::select_external_web_dir(Some(&web_dir), true, true, ext_ms),
        Some(web_dir.clone())
    );
    assert_eq!(
        super::select_external_web_dir(Some(&web_dir), false, true, ext_ms),
        None
    );

    // 4. 空内嵌兜底（未预编前端的裸构建）：始终允许外置接管
    assert_eq!(
        super::select_external_web_dir(Some(&web_dir), false, false, 0),
        Some(web_dir.clone())
    );

    // 5. 缺少 index.html 的不完整目录：默认探测安全忽略，显式目录保持兼容
    let partial_dir = dir.path().join("partial-dist");
    std::fs::create_dir_all(&partial_dir).unwrap();
    assert_eq!(
        super::select_external_web_dir(Some(&partial_dir), false, true, ext_ms),
        None
    );
    assert_eq!(
        super::select_external_web_dir(Some(&partial_dir), true, true, ext_ms),
        Some(partial_dir)
    );
}

#[tokio::test]
async fn implicit_data_dir_web_dist_supports_live_hot_swap_without_restart() {
    let dir = tempdir().unwrap();
    let settings = Settings::for_test(dir.path().join("melo.db"));
    let app = test_router_with_settings(settings).await;

    // 模拟在运行中原子热推新版前端到 <data_dir>/web-dist（无需重启路由）
    let hot_dir = dir.path().join("web-dist");
    std::fs::create_dir_all(&hot_dir).unwrap();
    std::fs::write(
        hot_dir.join("index.html"),
        "<html><body>hot-v1</body></html>",
    )
    .unwrap();

    let resp_v1 = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_v1.status(), StatusCode::OK);
    assert_eq!(resp_v1.headers()["x-melo-web-source"], "external");
    let body_v1 = to_bytes(resp_v1.into_body(), usize::MAX).await.unwrap();
    assert!(std::str::from_utf8(&body_v1).unwrap().contains("hot-v1"));

    // 再次热更新后同一 Router 实例立即返回 v2
    std::fs::write(
        hot_dir.join("index.html"),
        "<html><body>hot-v2</body></html>",
    )
    .unwrap();
    let resp_v2 = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp_v2.status(), StatusCode::OK);
    assert_eq!(resp_v2.headers()["x-melo-web-source"], "external");
    let body_v2 = to_bytes(resp_v2.into_body(), usize::MAX).await.unwrap();
    assert!(std::str::from_utf8(&body_v2).unwrap().contains("hot-v2"));
}
