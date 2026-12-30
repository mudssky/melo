use std::io::Write;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Query;
use axum::http::{HeaderValue, Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use serde::Deserialize;
use tokio::net::TcpListener;
use tower::ServiceExt;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use melo::daemon::app::AppState;
use melo::domain::plugin::{HttpBridgePolicy, PluginRegistry};

fn data_from_body(body: &[u8]) -> serde_json::Value {
    let envelope: serde_json::Value = serde_json::from_slice(body).expect("响应必须是 JSON");
    assert_eq!(envelope["code"], 0, "envelope={envelope}");
    envelope["data"].clone()
}

fn build_zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default();
        for (name, bytes) in entries {
            writer.start_file(*name, opts).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap();
    }
    cursor.into_inner()
}

fn tiny_png_bytes() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(32, 32, image::Rgba([24, 144, 255, 255]));
    let mut cursor = std::io::Cursor::new(Vec::new());
    img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
    cursor.into_inner()
}

#[derive(Deserialize)]
struct MockSearchQuery {
    title: String,
}

#[derive(Deserialize)]
struct MockLyricsQuery {
    external_id: String,
}

async fn start_mock_upstream() -> String {
    let png = Arc::new(tiny_png_bytes());
    let app = Router::new()
        .route(
            "/session",
            get(|| async {
                let mut resp = axum::Json(serde_json::json!({ "ok": true })).into_response();
                resp.headers_mut().append(
                    header::SET_COOKIE,
                    HeaderValue::from_static("NMTID=alpha123; Path=/"),
                );
                resp.headers_mut().append(
                    header::SET_COOKIE,
                    HeaderValue::from_static("MUSIC_A=beta456; Path=/"),
                );
                resp
            }),
        )
        .route(
            "/search",
            get(|Query(q): Query<MockSearchQuery>| async move {
                axum::Json(serde_json::json!({
                    "id": "track-777",
                    "title": q.title,
                    "artist": "Mock Singer",
                    "album": "Mock Best Album",
                    "year": 2024,
                    "genre": "Electronic",
                    "composer": "Mock Composer"
                }))
            }),
        )
        .route(
            "/lyrics",
            get(|Query(q): Query<MockLyricsQuery>| async move {
                axum::Json(serde_json::json!({
                    "id": q.external_id,
                    "krc": "[12000,1500]<0,500,0>晴<500,500,0>天<1000,500,0>啊",
                    "lrc": "[00:12.00]晴天啊",
                    "tlyric": "[00:12.00]Sunny Day"
                }))
            }),
        )
        .route(
            "/cover.png",
            get({
                let png = Arc::clone(&png);
                move || {
                    let bytes = (*png).clone();
                    async move { ([(header::CONTENT_TYPE, "image/png")], bytes) }
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn plugins_zip_install_state_masking_two_stage_scrape_and_only_empty_apply_e2e() {
    let base_url = start_mock_upstream().await;
    let harness = melo::test_support::TestHarness::new().await;
    let plugins_dir = harness.root.path().join("plugins");
    std::fs::create_dir_all(&plugins_dir).unwrap();

    // 插入一首仅含 title 的本地曲目（缺少 artist/album/year/cover/lyrics）
    let audio_path = harness.root.path().join("sample.flac");
    std::fs::write(&audio_path, b"fake-audio-for-overlay").unwrap();
    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    let now = "2026-12-30T00:00:00Z";
    let song_id: i64 = sqlx::query_scalar(
        "INSERT INTO songs (path, title, file_size, file_mtime, added_at, scanned_at, updated_at)
         VALUES (?, ?, 22, 1000, ?, ?, ?)
         RETURNING id",
    )
    .bind(audio_path.to_string_lossy().to_string())
    .bind("晴天")
    .bind(now)
    .bind(now)
    .bind(now)
    .fetch_one(&pool)
    .await
    .unwrap();

    let mut settings = harness.settings.clone();
    settings.plugins.enabled = true;
    settings.plugins.dirs = vec![plugins_dir.to_string_lossy().to_string()];
    // 开启只读曲库保护，验证刮削写回安全回落本地 Overlay 而不修改原文件
    settings.library.read_only = true;

    let mut state = AppState::for_test_with_settings(settings.clone()).await;
    state.plugins = Arc::new(PluginRegistry::load_from_settings_with_policy(
        &settings,
        HttpBridgePolicy::allow_loopback_for_tests(),
    ));
    let app = melo::daemon::server::router(state);

    // 1. 拒绝路径穿越 ZIP
    let evil_zip = build_zip_bytes(&[("../evil/manifest.json", b"{}")]);
    let evil_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/plugins/install")
                .header(header::CONTENT_TYPE, "application/zip")
                .body(Body::from(evil_zip))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(evil_resp.status(), StatusCode::BAD_REQUEST);

    // 2. 安装合法 .zip 插件（覆盖 config_schema、set_cookies、melo.cache、melo.crypto、两阶段 external_id）
    let manifest_json = serde_json::json!({
        "id": "e2e-mock-source",
        "name": "E2E Mock Source",
        "version": "1.2.0",
        "description": "端到端离线验证插件",
        "author": "melo",
        "entry": "index.js",
        "capabilities": ["metadata", "lyrics"],
        "permissions": {
            "domains": ["127.0.0.1"]
        },
        "config_schema": [
            {
                "key": "cookie",
                "label": "Cookie",
                "type": "secret",
                "required": false
            }
        ]
    })
    .to_string();

    let index_js = format!(
        r#"
const BASE = {base_url:?};
async function ensureCookieJar() {{
  const cached = await melo.cache.get('jar');
  if (cached) return JSON.parse(cached);
  const resp = await melo.http.fetch(BASE + '/session');
  const jar = {{ count: (resp.set_cookies || []).length, raw: resp.set_cookies || [] }};
  await melo.cache.set('jar', JSON.stringify(jar), 600);
  return jar;
}}

async function scrapeMetadata(req) {{
  const jar = await ensureCookieJar();
  const userSecret = melo.config.get('cookie') || '';
  const hash = melo.crypto.md5(req.title);
  melo.log('info', 'secret=' + userSecret + ' cookies=' + jar.count + ' hash=' + hash);
  const resp = await melo.http.fetch(BASE + '/search?title=' + encodeURIComponent(req.title));
  const data = JSON.parse(resp.body);
  return {{
    candidates: [{{
      external_id: data.id,
      title: data.title,
      artist: data.artist,
      album: data.album,
      year: data.year,
      genre: data.genre,
      composer: data.composer,
      comment: 'cookies=' + jar.count + ';hasSecret=' + Boolean(userSecret),
      cover_url: BASE + '/cover.png',
      confidence: 0.95
    }}]
  }};
}}

async function searchLyrics(req) {{
  const extId = req.external_id || 'fallback';
  const resp = await melo.http.fetch(BASE + '/lyrics?external_id=' + encodeURIComponent(extId));
  const data = JSON.parse(resp.body);
  return {{
    candidates: [{{
      id: data.id,
      title: req.title,
      artist: req.artist,
      format: 'krc',
      verbatim_lyrics: data.krc,
      synced_lyrics: data.lrc,
      translated_lyrics: data.tlyric
    }}]
  }};
}}

module.exports = {{ scrapeMetadata, searchLyrics }};
"#
    );

    let valid_zip = build_zip_bytes(&[
        ("e2e-mock-source/manifest.json", manifest_json.as_bytes()),
        ("e2e-mock-source/index.js", index_js.as_bytes()),
    ]);

    let install_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/plugins/install")
                .header(header::CONTENT_TYPE, "application/zip")
                .body(Body::from(valid_zip))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(install_resp.status(), StatusCode::OK);
    let installed = data_from_body(
        &to_bytes(install_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    assert_eq!(installed["id"], "e2e-mock-source");
    assert_eq!(installed["removable"], true);

    // 3. 更新插件凭据并验证脱敏（API 不回显明文 secret，传 null 时保留）
    let state_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/plugins/e2e-mock-source/state")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "enabled": true,
                        "priority": 10,
                        "config": { "cookie": "SUPER_SECRET_COOKIE_999" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(state_resp.status(), StatusCode::OK);
    let updated = data_from_body(&to_bytes(state_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(updated["priority"], 10);
    assert_eq!(updated["config_values"]["cookie"], "");
    assert_eq!(
        updated["configured_secret_keys"],
        serde_json::json!(["cookie"])
    );

    // 4. 聚合搜索（验证 set_cookies 保留 2 条、melo.config 注入 secret）
    let search_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/plugins/scrape/search")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"title":"晴天"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(search_resp.status(), StatusCode::OK);
    let search_data = data_from_body(&to_bytes(search_resp.into_body(), usize::MAX).await.unwrap());
    let first_cand = &search_data["candidates"][0];
    assert_eq!(first_cand["plugin_id"], "e2e-mock-source");
    assert_eq!(first_cand["external_id"], "track-777");
    assert_eq!(first_cand["comment"], "cookies=2;hasSecret=true");

    // 5. 两阶段解析（验证同源 external_id 精准 KRC 逐字歌词 + 封面代理抓取探测 32×32 PNG）
    let resolve_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/plugins/scrape/resolve")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "plugin_id": "e2e-mock-source",
                        "external_id": "track-777",
                        "title": "晴天",
                        "cover_url": format!("{base_url}/cover.png"),
                        "fetch_cover": true,
                        "prefer_verbatim": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resolve_resp.status(), StatusCode::OK);
    let resolved = data_from_body(
        &to_bytes(resolve_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    assert_eq!(resolved["cover_width"], 32);
    assert_eq!(resolved["cover_height"], 32);
    assert_eq!(resolved["cover_mime"], "image/png");
    assert!(
        resolved["cover_preview_data_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(resolved["lyrics_candidates"][0]["id"], "track-777");
    assert_eq!(resolved["lyrics_candidates"][0]["format"], "krc");

    // 6. 批量缺失扫描与预览
    let batch_cand_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/plugins/scrape/batch/candidates")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"missing_cover":true,"missing_lyrics":true,"missing_tags":true}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(batch_cand_resp.status(), StatusCode::OK);
    let batch_cands = data_from_body(
        &to_bytes(batch_cand_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    assert_eq!(batch_cands["total_matching"], 1);
    assert_eq!(batch_cands["items"][0]["song_id"], song_id);

    // 7. only_empty 安全写回（只读曲库自动回落本地 Overlay，不覆盖已有 title）
    let apply_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/plugins/scrape/apply")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "song_id": song_id,
                        "mode": "only_empty",
                        "fields": {
                            "title": "不应覆盖的标题",
                            "artist": "Mock Singer",
                            "album": "Mock Best Album",
                            "year": 2024,
                            "genre": "Electronic",
                            "composer": "Mock Composer"
                        },
                        "apply_cover": true,
                        "cover_data_url": resolved["cover_preview_data_url"],
                        "apply_lyrics": true,
                        "lyrics_text": resolved["lyrics_candidates"][0]["verbatim_lyrics"],
                        "lyrics_format": "krc",
                        "allow_overlay_fallback": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(apply_resp.status(), StatusCode::OK);
    let applied = data_from_body(&to_bytes(apply_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(applied["cover_saved"], true);
    assert_eq!(applied["lyrics_saved"], true);
    let skipped: Vec<String> = applied["skipped_fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(
        skipped.contains(&"title".to_string()),
        "skipped={skipped:?}"
    );
    // 确认音频原文件未被触碰
    assert_eq!(
        std::fs::read(&audio_path).unwrap(),
        b"fake-audio-for-overlay"
    );

    // 8. 卸载插件并验证清理
    let del_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/plugins/e2e-mock-source")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_resp.status(), StatusCode::OK);
    assert!(!plugins_dir.join("e2e-mock-source").exists());
}
