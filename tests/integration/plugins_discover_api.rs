use std::io::Write;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use melo::core::config::settings::Settings;
use melo::daemon::app::AppState;
use melo::daemon::server::router;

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

fn data_from_body(body: &[u8]) -> Value {
    let envelope: Value = serde_json::from_slice(body).expect("response must be JSON");
    assert_eq!(envelope["code"], 0, "envelope={envelope}");
    envelope["data"].clone()
}

#[tokio::test]
async fn discover_capability_end_to_end_and_image_proxy_enforces_domain_whitelist() {
    let tmp = tempfile::tempdir().unwrap();
    let plugin_dir = tmp.path().join("plugins");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    let mut settings = Settings::for_test(tmp.path().join("melo.db"));
    settings.plugins.enabled = true;
    settings.plugins.dirs = vec![plugin_dir.to_string_lossy().into_owned()];

    let state = AppState::for_test_with_settings(settings).await;
    let app = router(state.clone());

    let manifest = json!({
        "id": "demo-discover",
        "name": "Demo Discover",
        "version": "0.1.0",
        "entry": "index.js",
        "capabilities": ["discover"],
        "permissions": {
            "domains": ["allowed.example.com"]
        }
    });
    let script = r#"
function getTopLists() {
  return {
    groups: [
      {
        title: "官方榜",
        items: [
          {
            id: "hot-1",
            title: "热歌榜",
            description: "每日热播",
            cover_url: "https://allowed.example.com/hot.jpg",
            update_frequency: "每天更新",
            play_count: 123456
          }
        ]
      }
    ]
  };
}
function getTopListDetail(req) {
  return {
    id: req.id,
    title: "热歌榜",
    description: "每日热播",
    cover_url: "https://allowed.example.com/hot.jpg",
    has_more: false,
    tracks: [
      {
        id: "t-1",
        title: "晴天",
        artist: "周杰伦",
        album: "叶惠美",
        duration_seconds: 269,
        cover_url: "https://allowed.example.com/song.jpg"
      }
    ]
  };
}
function getRecommendSheetTags() {
  return {
    pinned: [{ id: "华语", name: "华语" }],
    groups: [{ title: "语种", tags: [{ id: "华语", name: "华语" }, { id: "日语", name: "日语" }] }]
  };
}
function getRecommendSheets(req) {
  return {
    has_more: true,
    sheets: [
      {
        id: "sheet-1",
        title: "深夜写码：" + (req.tag || "全部"),
        artist: "Melo 编辑部",
        cover_url: "https://allowed.example.com/sheet.jpg",
        play_count: 9876,
        track_count: 20
      }
    ]
  };
}
function getSheetDetail(req) {
  return {
    id: req.id,
    title: "深夜写码",
    artist: "Melo 编辑部",
    has_more: false,
    tracks: [
      {
        id: "t-2",
        title: "夜曲",
        artist: "周杰伦",
        album: "十一月的萧邦",
        duration_seconds: 226
      }
    ]
  };
}
module.exports = {
  getTopLists,
  getTopListDetail,
  getRecommendSheetTags,
  getRecommendSheets,
  getSheetDetail
};
"#;
    let zip_bytes = build_zip_bytes(&[
        (
            "demo-discover/manifest.json",
            manifest.to_string().as_bytes(),
        ),
        ("demo-discover/index.js", script.as_bytes()),
    ]);

    // 1. 安装 discover 插件
    let install_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/plugins/install")
                .header(header::CONTENT_TYPE, "application/zip")
                .body(Body::from(zip_bytes))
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
    assert_eq!(installed["id"], "demo-discover");
    assert!(
        installed["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "discover")
    );

    // 2. 榜单分组
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/plugins/discover/top-lists")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "plugin_id": "demo-discover" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let top_lists = data_from_body(&to_bytes(resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(top_lists["plugin_id"], "demo-discover");
    assert_eq!(top_lists["groups"][0]["items"][0]["id"], "hot-1");

    // 3. 榜单详情
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/plugins/discover/top-lists/detail")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "plugin_id": "demo-discover", "id": "hot-1", "page": 1 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let detail = data_from_body(&to_bytes(resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(detail["tracks"][0]["title"], "晴天");
    assert_eq!(detail["tracks"][0]["plugin_id"], "demo-discover");

    // 4. 推荐歌单标签 & 分页歌单 & 歌单详情
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/plugins/discover/sheets/tags")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "plugin_id": "demo-discover" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let tags = data_from_body(&to_bytes(resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(tags["pinned"][0]["name"], "华语");

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/plugins/discover/sheets")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "plugin_id": "demo-discover", "tag": "华语", "page": 1 }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let sheets = data_from_body(&to_bytes(resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(sheets["sheets"][0]["title"], "深夜写码：华语");
    assert_eq!(sheets["has_more"], true);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/plugins/discover/sheets/detail")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "plugin_id": "demo-discover", "id": "sheet-1" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let sheet_detail = data_from_body(&to_bytes(resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(sheet_detail["tracks"][0]["title"], "夜曲");

    // 5. 封面代理必须强制校验插件白名单：未授权域名返回 403
    let evil_img = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/plugins/demo-discover/image?url=https%3A%2F%2Fevil.example.org%2Fx.png")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(evil_img.status(), StatusCode::FORBIDDEN);
}
