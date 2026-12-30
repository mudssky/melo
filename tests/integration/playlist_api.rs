use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

/// 从统一响应壳中取出 data 字段。
///
/// # 参数
/// - `body`：HTTP 响应体字节
///
/// # 返回值
/// - `serde_json::Value`：业务 data
fn data_from_body(body: &[u8]) -> serde_json::Value {
    let envelope: serde_json::Value = serde_json::from_slice(body).expect("响应必须是 JSON");
    assert_eq!(envelope["code"], 0, "envelope={envelope}");
    envelope["data"].clone()
}

#[tokio::test]
async fn playlist_api_crud_load_and_sync() {
    let harness = melo::test_support::TestHarness::new().await;
    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;
    harness
        .seed_song("I beg you", "Aimer", "Penny Rain", 2019)
        .await;
    harness
        .write_config(
            r#"
        [playlists.smart.aimer]
        query = 'artist:"Aimer"'
        "#,
        )
        .await;

    // 写入真实音频文件，确保 load --play 链路可起播。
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

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let create = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Favorites","description":"top"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::OK);

    let add = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/Favorites/add")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"song_ids":[1,2]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add.status(), StatusCode::OK);

    let list = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let list_body = to_bytes(list.into_body(), usize::MAX).await.unwrap();
    let list_data = data_from_body(&list_body);
    assert!(
        list_data
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["name"] == "Favorites" && item["kind"] == "static")
    );
    assert!(
        list_data
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["name"] == "aimer" && item["kind"] == "smart")
    );

    let show = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists/Favorites")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(show.status(), StatusCode::OK);
    let show_body = to_bytes(show.into_body(), usize::MAX).await.unwrap();
    let show_data = data_from_body(&show_body);
    assert_eq!(show_data["kind"], "static");
    assert_eq!(show_data["count"], 2);

    let rename = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/Favorites/rename")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Loved"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rename.status(), StatusCode::OK);

    let remove = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/Loved/remove")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"song_ids":[2]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(remove.status(), StatusCode::OK);

    let load = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/Loved/load?mode=replace&play=true")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(load.status(), StatusCode::OK);
    let load_body = to_bytes(load.into_body(), usize::MAX).await.unwrap();
    let load_data = data_from_body(&load_body);
    assert_eq!(load_data["mode"], "replace");
    assert_eq!(load_data["played"], true);
    assert_eq!(load_data["count"], 1);

    let sync = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/sync")
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    let sync_status = sync.status();
    let sync_body = to_bytes(sync.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        sync_status,
        StatusCode::OK,
        "body={}",
        String::from_utf8_lossy(&sync_body)
    );
    let sync_data = data_from_body(&sync_body);
    assert_eq!(sync_data["kind"], "smart");
    assert_eq!(sync_data["noop"], false);
    assert_eq!(sync_data["message"], "synced");
    assert_eq!(sync_data["added"], 2);
    assert_eq!(sync_data["removed"], 0);
    assert_eq!(sync_data["total"], 2);

    let delete = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/playlists/Loved")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete.status(), StatusCode::OK);

    let missing = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists/Loved")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn playlist_api_rename_conflict_returns_stable_code() {
    let harness = melo::test_support::TestHarness::new().await;
    let service = harness.playlist_service();
    service.create_static("A", None).await.unwrap();
    service.create_static("B", None).await.unwrap();
    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/A/rename")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"B"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let envelope: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(envelope["msg"], "playlist_conflict");
}

#[tokio::test]
async fn folder_playlist_browse_pin_batch_recursive_and_snapshot() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_root = harness.root.path().join("MusicLibrary");
    std::fs::create_dir_all(music_root.join("VocaloidCN/Sub")).unwrap();
    std::fs::create_dir_all(music_root.join("ACG")).unwrap();
    std::fs::create_dir_all(music_root.join("Others")).unwrap();

    std::fs::write(music_root.join("VocaloidCN/赤伶.mp3"), b"audio-1").unwrap();
    std::fs::write(music_root.join("VocaloidCN/Sub/大氿歌.mp3"), b"audio-2").unwrap();
    std::fs::write(music_root.join("ACG/夜曲.mp3"), b"audio-3").unwrap();
    std::fs::write(music_root.join("Others/杂项.mp3"), b"audio-4").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    // 1. 注册曲库根目录并扫描
    let create_root = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/roots")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "path": music_root.to_string_lossy(),
                        "name": "主曲库"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_root.status(), StatusCode::OK);
    let root_id =
        data_from_body(&to_bytes(create_root.into_body(), usize::MAX).await.unwrap())["id"]
            .as_i64()
            .unwrap();

    let scan = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "path": music_root.to_string_lossy() }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan.status(), StatusCode::OK);

    // 2. 浏览曲库顶层文件夹
    let browse = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/folders?root_id={root_id}&recursive=true"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(browse.status(), StatusCode::OK);
    let browse_data = data_from_body(&to_bytes(browse.into_body(), usize::MAX).await.unwrap());
    assert_eq!(browse_data["current_root_id"], root_id);
    assert_eq!(browse_data["subfolders"].as_array().unwrap().len(), 3);
    assert_eq!(browse_data["songs"].as_array().unwrap().len(), 4);

    // 3. 固定 VocaloidCN（默认递归包含 Sub/大氿歌，共 2 首）
    let pin = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/folder")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "root_id": root_id,
                        "relative_dir": "VocaloidCN",
                        "recursive": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pin.status(), StatusCode::OK);
    let pin_data = data_from_body(&to_bytes(pin.into_body(), usize::MAX).await.unwrap());
    assert_eq!(pin_data["name"], "VocaloidCN");
    assert_eq!(pin_data["kind"], "folder");

    let show_rec = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists/VocaloidCN")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(show_rec.status(), StatusCode::OK);
    let show_rec_data = data_from_body(&to_bytes(show_rec.into_body(), usize::MAX).await.unwrap());
    assert_eq!(show_rec_data["kind"], "folder");
    assert_eq!(show_rec_data["count"], 2);
    assert_eq!(show_rec_data["folder_spec"]["recursive"], true);

    // 4. 切换为仅当前层（recursive=false），数量立即实时变为 1 首
    let toggle = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/playlists/VocaloidCN/folder")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"recursive":false}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(toggle.status(), StatusCode::OK);

    let show_direct = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists/VocaloidCN")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let show_direct_data =
        data_from_body(&to_bytes(show_direct.into_body(), usize::MAX).await.unwrap());
    assert_eq!(show_direct_data["count"], 1);
    assert_eq!(show_direct_data["folder_spec"]["recursive"], false);

    // 5. 批量固定剩余一级目录，排除 Others（应只新建 ACG，跳过 VocaloidCN 与 Others）
    let batch = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/folder/batch")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "root_id": root_id,
                        "exclude_dirs": ["Others"],
                        "recursive": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(batch.status(), StatusCode::OK);
    let batch_data = data_from_body(&to_bytes(batch.into_body(), usize::MAX).await.unwrap());
    assert_eq!(batch_data["created"], serde_json::json!(["ACG"]));
    assert_eq!(batch_data["skipped"].as_array().unwrap().len(), 2);

    // 6. 将 ACG 文件夹歌单另存为静态歌单快照
    let snap = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/ACG/snapshot")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"ACG 精选快照"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(snap.status(), StatusCode::OK);
    let snap_data = data_from_body(&to_bytes(snap.into_body(), usize::MAX).await.unwrap());
    assert_eq!(snap_data["name"], "ACG 精选快照");
    assert_eq!(snap_data["count"], 1);
}

#[tokio::test]
async fn playlist_import_export_five_formats_and_server_dir_batch() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_root = harness.root.path().join("MusicLibrary");
    let playlist_dir = music_root.join("Others/playlist");
    std::fs::create_dir_all(music_root.join("VocaloidCN")).unwrap();
    std::fs::create_dir_all(&playlist_dir).unwrap();

    std::fs::write(music_root.join("VocaloidCN/赤伶 - HITA.mp3"), b"audio-chi").unwrap();
    std::fs::write(music_root.join("VocaloidCN/大氿歌.mp3"), b"audio-da").unwrap();

    // 写入一个带 Windows 绝对路径的 .m3u8 供服务端目录批量导入测试
    let win_m3u8 = "#EXTM3U\r\nD:\\BaiduSyncdisk\\MusicLibrary\\VocaloidCN\\赤伶 - HITA.mp3\r\nD:\\BaiduSyncdisk\\MusicLibrary\\VocaloidCN\\大氿歌.mp3\r\nD:\\BaiduSyncdisk\\MusicLibrary\\Missing\\找不到的歌.mp3\r\n";
    std::fs::write(playlist_dir.join("VocaloidCN.m3u8"), win_m3u8).unwrap();

    let mut settings = harness.settings.clone();
    settings.library.browse_allowed_roots = vec![music_root.to_string_lossy().into_owned()];
    let app = melo::daemon::app::test_router_with_settings(settings).await;

    // 注册根并扫描
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/roots")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "path": music_root.to_string_lossy() }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "path": music_root.to_string_lossy() }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    // 1. 服务端目录浏览歌单文件
    let browse_url = reqwest::Url::parse_with_params(
        "http://localhost/api/playlists/import/server-files",
        &[("path", playlist_dir.to_string_lossy().as_ref())],
    )
    .unwrap();
    let browse_uri = format!(
        "{}?{}",
        browse_url.path(),
        browse_url.query().unwrap_or_default()
    );
    let browse = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(browse_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(browse.status(), StatusCode::OK);
    let browse_data = data_from_body(&to_bytes(browse.into_body(), usize::MAX).await.unwrap());
    assert_eq!(browse_data["files"].as_array().unwrap().len(), 1);
    assert_eq!(browse_data["files"][0]["name"], "VocaloidCN.m3u8");

    // 2. Dry-Run 预览服务端 .m3u8（Windows 反斜杠路径自动剥离重映射命中 2/3）
    let preview = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/import/preview")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "server_path": playlist_dir.join("VocaloidCN.m3u8").to_string_lossy()
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preview.status(), StatusCode::OK);
    let preview_data = data_from_body(&to_bytes(preview.into_body(), usize::MAX).await.unwrap());
    assert_eq!(preview_data["format"], "m3u8");
    assert_eq!(preview_data["matched_count"], 2);
    assert_eq!(preview_data["missing_count"], 1);

    // 3. 批量导入服务端目录
    let batch = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/import/server-dir")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "dir_path": playlist_dir.to_string_lossy(),
                        "conflict_strategy": "rename"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(batch.status(), StatusCode::OK);
    let batch_data = data_from_body(&to_bytes(batch.into_body(), usize::MAX).await.unwrap());
    assert_eq!(batch_data["imported_playlists"], 1);
    assert_eq!(batch_data["imported_songs"], 2);

    // 4. 依次导出全部 5 种格式，并验证可反向导入
    for (fmt, expected_snippet) in [
        ("m3u8", "#EXTM3U"),
        ("json", "\"schema_version\": 1"),
        ("pls", "[playlist]"),
        ("xspf", "<trackList>"),
        ("csv", "title,artist,album"),
    ] {
        let export = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/playlists/VocaloidCN/export?format={fmt}&path_mode=relative"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(export.status(), StatusCode::OK, "format={fmt}");
        let body = to_bytes(export.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.contains(expected_snippet), "format={fmt}, text={text}");

        let re_preview = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/playlists/import/preview")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::json!({
                            "content": text,
                            "file_name": format!("roundtrip.{fmt}")
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            re_preview.status(),
            StatusCode::OK,
            "re_preview format={fmt}"
        );
        let re_data = data_from_body(&to_bytes(re_preview.into_body(), usize::MAX).await.unwrap());
        assert_eq!(
            re_data["matched_count"], 2,
            "roundtrip mismatch for {fmt}: {re_data}"
        );
    }
}

fn solid_png_bytes(rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode png");
    buf.into_inner()
}

#[tokio::test]
async fn playlist_and_folder_summaries_return_deduped_covers_duration_and_updated_at() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_root = harness.root.path().join("MusicRoot");
    let dir_a = music_root.join("Anime");
    std::fs::create_dir_all(&dir_a).unwrap();

    let fixture_mp3 =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3");
    // 5 首曲目：前两首共享完全相同的封面内容（去重后只占 1 格），其余 3 首各不相同 -> 恰好凑齐 4 张去重封面
    let covers = [
        ("01-dup-a", [220, 40, 40]),
        ("02-dup-b", [220, 40, 40]),
        ("03-green", [40, 200, 80]),
        ("04-blue", [40, 120, 240]),
        ("05-gold", [240, 190, 30]),
    ];
    for (stem, rgb) in covers {
        std::fs::copy(&fixture_mp3, dir_a.join(format!("{stem}.mp3"))).unwrap();
        std::fs::write(dir_a.join(format!("{stem}.png")), solid_png_bytes(rgb)).unwrap();
    }

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let root_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/roots")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "path": music_root.to_string_lossy() }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(root_resp.status(), StatusCode::OK);
    let root_id = data_from_body(&to_bytes(root_resp.into_body(), usize::MAX).await.unwrap())["id"]
        .as_i64()
        .unwrap();

    let scan_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "path": music_root.to_string_lossy() }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan_resp.status(), StatusCode::OK);

    // 1. 验证未固定文件夹摘要返回去重后的 4 个 cover_song_ids、非零总时长与 updated_at
    let folders_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/library/folders?root_id={root_id}&recursive=false"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(folders_resp.status(), StatusCode::OK);
    let folders_data = data_from_body(
        &to_bytes(folders_resp.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    let anime_folder = &folders_data["subfolders"][0];
    assert_eq!(anime_folder["name"], "Anime");
    assert_eq!(anime_folder["song_count"], 5);
    assert_eq!(anime_folder["cover_song_ids"].as_array().unwrap().len(), 4);
    assert!(anime_folder["total_duration_seconds"].as_f64().unwrap() > 0.0);
    assert!(
        anime_folder["updated_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );

    // 2. 创建静态歌单并加入全部 5 首歌，验证去重封面数仍为 4、且带总时长和 updated_at
    let songs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=20&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let song_ids: Vec<i64> =
        data_from_body(&to_bytes(songs_resp.into_body(), usize::MAX).await.unwrap())["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_i64().unwrap())
            .collect();
    assert_eq!(song_ids.len(), 5);

    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"四宫格精选"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/%E5%9B%9B%E5%AE%AB%E6%A0%BC%E7%B2%BE%E9%80%89/add")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "song_ids": song_ids }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    // 固定 Anime 目录为文件夹歌单
    let _ = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/folder")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "root_id": root_id,
                        "relative_dir": "Anime",
                        "recursive": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/playlists")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_items = data_from_body(&to_bytes(list_resp.into_body(), usize::MAX).await.unwrap());
    let arr = list_items.as_array().unwrap();

    let static_pl = arr.iter().find(|p| p["name"] == "四宫格精选").unwrap();
    assert_eq!(static_pl["count"], 5);
    assert_eq!(static_pl["cover_song_ids"].as_array().unwrap().len(), 4);
    assert!(static_pl["total_duration_seconds"].as_f64().unwrap() > 0.0);
    assert!(
        static_pl["updated_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );

    let folder_pl = arr.iter().find(|p| p["name"] == "Anime").unwrap();
    assert_eq!(folder_pl["kind"], "folder");
    assert_eq!(folder_pl["count"], 5);
    assert_eq!(folder_pl["cover_song_ids"].as_array().unwrap().len(), 4);
    assert!(folder_pl["total_duration_seconds"].as_f64().unwrap() > 0.0);
    assert!(
        folder_pl["updated_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
}
