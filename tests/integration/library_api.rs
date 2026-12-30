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
async fn library_scan_list_show_search_stats_lyrics_and_artwork() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("blue-bird.mp3");
    std::fs::write(&song_path, b"fake-audio").unwrap();
    std::fs::write(music_dir.join("cover.jpg"), b"jpeg").unwrap();
    std::fs::write(music_dir.join("blue-bird.lrc"), "[00:01.00]sidecar words").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let scan_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"path":{}}}"#,
                    serde_json::to_string(&music_dir).unwrap()
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan_response.status(), StatusCode::OK);
    let scan_body = to_bytes(scan_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let scan_data = data_from_body(&scan_body);
    assert_eq!(scan_data["song_count"], 1);

    let list_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_response.status(), StatusCode::OK);
    let list_body = to_bytes(list_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let list_data = data_from_body(&list_body);
    assert_eq!(list_data["total"], 1);
    assert_eq!(list_data["items"][0]["title"], "blue-bird");
    let song_id = list_data["items"][0]["id"].as_i64().unwrap();

    let show_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(show_response.status(), StatusCode::OK);
    let show_body = to_bytes(show_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let show_data = data_from_body(&show_body);
    assert_eq!(show_data["id"], song_id);
    assert!(
        show_data["path"]
            .as_str()
            .unwrap()
            .contains("blue-bird.mp3")
    );

    let search_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/search?query=blue")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(search_response.status(), StatusCode::OK);
    let search_body = to_bytes(search_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let search_data = data_from_body(&search_body);
    assert_eq!(search_data["total"], 1);

    let stats_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/stats")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stats_response.status(), StatusCode::OK);
    let stats_body = to_bytes(stats_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let stats_data = data_from_body(&stats_body);
    assert_eq!(stats_data["songs"], 1);

    let artists_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/artists")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(artists_response.status(), StatusCode::OK);
    let artists_body = to_bytes(artists_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let artists_data = data_from_body(&artists_body);
    assert!(!artists_data.as_array().unwrap().is_empty());

    let albums_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/albums")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(albums_response.status(), StatusCode::OK);

    let lyrics_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/songs/{song_id}/lyrics"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(lyrics_response.status(), StatusCode::OK);
    let lyrics_body = to_bytes(lyrics_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let lyrics_data = data_from_body(&lyrics_body);
    assert_eq!(lyrics_data["lyrics"], "sidecar words");
    assert_eq!(lyrics_data["plain"], "sidecar words");
    assert_eq!(lyrics_data["lyrics_source_kind"], "sidecar");
    assert_eq!(lyrics_data["timed"][0]["text"], "sidecar words");
    assert_eq!(lyrics_data["timed"][0]["timestamp_seconds"], 1.0);

    let artwork_response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/artwork/song/{song_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(artwork_response.status(), StatusCode::OK);
    let artwork_body = to_bytes(artwork_response.into_body(), usize::MAX)
        .await
        .unwrap();
    let artwork_data = data_from_body(&artwork_body);
    assert_eq!(artwork_data["owner_kind"], "song");
    assert_eq!(artwork_data["source_kind"], "sidecar");
}

#[tokio::test]
async fn library_api_supports_independent_favorites_half_star_rating_and_filtering() {
    let mut harness = melo::test_support::TestHarness::new().await;
    // 开启全局只读曲库保护，验证纯 SQLite 喜欢与半星评分不受只读文件保护拦截
    harness.settings.library.read_only = true;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    std::fs::write(music_dir.join("alpha.mp3"), b"audio-alpha-111").unwrap();
    std::fs::write(music_dir.join("beta.mp3"), b"audio-beta-222").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;
    let scan_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/scan")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"path":{}}}"#,
                    serde_json::to_string(&music_dir).unwrap()
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(scan_resp.status(), StatusCode::OK);

    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let items =
        data_from_body(&to_bytes(list_resp.into_body(), usize::MAX).await.unwrap())["items"]
            .as_array()
            .unwrap()
            .clone();
    assert_eq!(items.len(), 2);
    let song_a = items[0]["id"].as_i64().unwrap();
    let song_b = items[1]["id"].as_i64().unwrap();

    // 1. song_a 仅点红心，不改评分（完全独立）
    let fav_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/library/songs/{song_a}/preference"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"is_favorite":true}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fav_resp.status(), StatusCode::OK);
    let fav_data = data_from_body(&to_bytes(fav_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(fav_data["is_favorite"], true);
    assert_eq!(fav_data["rating"], 0);

    // 2. song_b 仅打 4.5 星（rating=9），不点红心（完全独立）
    let rate_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/library/songs/{song_b}/preference"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"rating":9}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rate_resp.status(), StatusCode::OK);
    let rate_data = data_from_body(&to_bytes(rate_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(rate_data["is_favorite"], false);
    assert_eq!(rate_data["rating"], 9);
    assert!(rate_data["rated_at"].is_string());

    // 3. 校验非法评分 > 10 返回 400
    let bad_rate = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/library/songs/{song_b}/preference"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"rating":11}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_rate.status(), StatusCode::BAD_REQUEST);

    // 4. 按 favorite=true 过滤只命中 song_a；按 SmartQuery rating>=4.5 只命中 song_b
    let fav_list = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?favorite=true&limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let fav_page = data_from_body(&to_bytes(fav_list.into_body(), usize::MAX).await.unwrap());
    assert_eq!(fav_page["total"], 1);
    assert_eq!(fav_page["items"][0]["id"], song_a);
    assert_eq!(fav_page["items"][0]["is_favorite"], true);

    let rated_search = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/search?query=rating%3E%3D4.5&limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let rated_page = data_from_body(
        &to_bytes(rated_search.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    assert_eq!(rated_page["total"], 1);
    assert_eq!(rated_page["items"][0]["id"], song_b);
    assert_eq!(rated_page["items"][0]["rating"], 9);

    // 5. /api/library/stats 返回精确 favorites 计数
    let stats_resp = app
        .oneshot(
            Request::builder()
                .uri("/api/library/stats")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let stats_data = data_from_body(&to_bytes(stats_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(stats_data["favorites"], 1);
}

#[tokio::test]
async fn library_songs_sorting_and_view_preferences_persist_on_read_only_library() {
    let harness = melo::test_support::TestHarness::new().await;
    harness.seed_song("Zeta", "B-Artist", "Album", 2020).await;
    harness.seed_song("Alpha", "A-Artist", "Album", 2024).await;
    let id_old: i64 = 1;
    let id_new: i64 = 2;

    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE songs SET added_at = '2021-01-01T00:00:00Z', file_mtime = 1609459200, rating = 10, duration_seconds = 300.0 WHERE id = ?",
    )
    .bind(id_old)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE songs SET added_at = '2025-06-15T12:00:00Z', file_mtime = 1750000000, rating = 6, duration_seconds = 180.0 WHERE id = ?",
    )
    .bind(id_new)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let mut settings = harness.settings.clone();
    settings.library.read_only = true;
    let app = melo::daemon::app::test_router_with_settings(settings).await;

    // 1. 按 added_at 倒序：新歌在前
    let by_added = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?sort_by=added_at&sort_order=desc&limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(by_added.status(), StatusCode::OK);
    let added_page = data_from_body(&to_bytes(by_added.into_body(), usize::MAX).await.unwrap());
    assert_eq!(added_page["items"][0]["id"], id_new);
    assert_eq!(added_page["items"][0]["added_at"], "2025-06-15T12:00:00Z");
    assert_eq!(added_page["items"][1]["id"], id_old);

    // 2. 按 rating 倒序：高分老歌在前
    let by_rating = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?sort_by=rating&sort_order=desc&limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let rating_page = data_from_body(&to_bytes(by_rating.into_body(), usize::MAX).await.unwrap());
    assert_eq!(rating_page["items"][0]["id"], id_old);

    // 3. 按 title 升序：Alpha 在前
    let by_title = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?sort_by=title&sort_order=asc&limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let title_page = data_from_body(&to_bytes(by_title.into_body(), usize::MAX).await.unwrap());
    assert_eq!(title_page["items"][0]["id"], id_new);

    // 4. 在 read_only 曲库下保存并回读后端视图排序偏好
    let put_pref = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/user/view-preferences/folders")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"sort_by":"added_at","sort_order":"desc"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_pref.status(), StatusCode::OK);
    let saved_pref = data_from_body(&to_bytes(put_pref.into_body(), usize::MAX).await.unwrap());
    assert_eq!(saved_pref["view_key"], "folders");
    assert_eq!(saved_pref["sort_by"], "added_at");
    assert_eq!(saved_pref["sort_order"], "desc");

    let list_prefs = app
        .oneshot(
            Request::builder()
                .uri("/api/user/view-preferences")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_prefs.status(), StatusCode::OK);
    let prefs_data = data_from_body(&to_bytes(list_prefs.into_body(), usize::MAX).await.unwrap());
    assert_eq!(prefs_data["items"].as_array().unwrap().len(), 1);
    assert_eq!(prefs_data["items"][0]["view_key"], "folders");
}

#[tokio::test]
async fn library_albums_return_cover_song_id_and_album_detail_tracks() {
    let harness = melo::test_support::TestHarness::new().await;
    harness
        .seed_song("Track 2", "Aimer", "Sun Dance", 2019)
        .await;
    harness
        .seed_song("Track 1", "Aimer", "Sun Dance", 2019)
        .await;

    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    sqlx::query("UPDATE songs SET track_no = 2 WHERE id = 1")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE songs SET album_id = (SELECT album_id FROM songs WHERE id = 1), track_no = 1 WHERE id = 2")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let list = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/albums")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let albums = data_from_body(&to_bytes(list.into_body(), usize::MAX).await.unwrap());
    let arr = albums.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["title"], "Sun Dance");
    assert_eq!(arr[0]["artist"], "Aimer");
    assert_eq!(arr[0]["song_count"], 2);
    assert!(arr[0]["cover_song_id"].as_i64().is_some());
    assert_eq!(
        arr[0]["preview_tracks"],
        serde_json::json!(["Track 1", "Track 2"])
    );
    let album_id = arr[0]["id"].as_i64().unwrap();

    let detail = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/albums/{album_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(detail.status(), StatusCode::OK);
    let detail_data = data_from_body(&to_bytes(detail.into_body(), usize::MAX).await.unwrap());
    assert_eq!(detail_data["title"], "Sun Dance");
    assert_eq!(detail_data["songs"].as_array().unwrap().len(), 2);
    // 按 track_no 升序排列：Track 1 在前、Track 2 在后
    assert_eq!(detail_data["songs"][0]["title"], "Track 1");
    assert_eq!(detail_data["songs"][1]["title"], "Track 2");

    let missing = app
        .oneshot(
            Request::builder()
                .uri("/api/library/albums/999999")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn library_artists_aggregation_detail_and_song_album_field() {
    let harness = melo::test_support::TestHarness::new().await;
    harness
        .seed_song("Kataomoi", "Aimer", "daydream", 2016)
        .await;
    harness
        .seed_song("Chouchou Musubi", "Aimer", "daydream", 2016)
        .await;
    harness
        .seed_song("Ref:rain", "Aimer", "Sun Dance", 2019)
        .await;
    harness
        .seed_song("Lemon", "Kenshi Yonezu", "STRAY SHEEP", 2020)
        .await;

    // 复用同专辑 album_id，模拟真实扫描器对同艺人同名专辑的去重归并
    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE songs SET album_id = (SELECT album_id FROM songs WHERE id = 1) WHERE id = 2",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    // 1. /api/library/songs 返回 album 字段，支撑前端歌单/收藏按专辑分组
    let songs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/songs?limit=10&offset=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(songs_resp.status(), StatusCode::OK);
    let songs_page = data_from_body(&to_bytes(songs_resp.into_body(), usize::MAX).await.unwrap());
    let song_items = songs_page["items"].as_array().unwrap();
    assert_eq!(song_items.len(), 4);
    assert!(
        song_items
            .iter()
            .any(|item| item["title"] == "Kataomoi" && item["album"] == "daydream")
    );

    // 2. /api/library/artists 返回聚合计数、代表封面曲目与最近加入时间，按曲目数降序
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/artists")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let artists = data_from_body(&to_bytes(list_resp.into_body(), usize::MAX).await.unwrap());
    let arr = artists.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["name"], "Aimer");
    assert_eq!(arr[0]["song_count"], 3);
    assert_eq!(arr[0]["album_count"], 2);
    assert!(arr[0]["cover_song_id"].as_i64().is_some());
    assert!(arr[0]["latest_added_at"].as_str().is_some());
    assert_eq!(arr[1]["name"], "Kenshi Yonezu");
    assert_eq!(arr[1]["song_count"], 1);
    assert_eq!(arr[1]["album_count"], 1);

    let aimer_id = arr[0]["id"].as_i64().unwrap();

    // 3. /api/library/artists/{id} 返回该艺人摘要、专辑列表与全部曲目
    let detail_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/library/artists/{aimer_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(detail_resp.status(), StatusCode::OK);
    let detail = data_from_body(&to_bytes(detail_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(detail["name"], "Aimer");
    assert_eq!(detail["song_count"], 3);
    assert_eq!(detail["album_count"], 2);
    assert_eq!(detail["albums"].as_array().unwrap().len(), 2);
    assert_eq!(detail["songs"].as_array().unwrap().len(), 3);
    assert!(
        detail["songs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["album"].as_str().is_some())
    );

    // 4. 不存在的艺人返回 404
    let missing = app
        .oneshot(
            Request::builder()
                .uri("/api/library/artists/999999")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
