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

fn write_test_wav_for_fingerprint(
    path: &std::path::Path,
    sample_rate: u32,
    duration_secs: f64,
    leading_silence_secs: f64,
) {
    let channels: u16 = 2;
    let silence_frames = (sample_rate as f64 * leading_silence_secs) as usize;
    let music_frames = (sample_rate as f64 * duration_secs) as usize;
    let total_frames = silence_frames + music_frames;
    let data_bytes = (total_frames * usize::from(channels) * 2) as u32;

    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36u32 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * u32::from(channels) * 2).to_le_bytes());
    buf.extend_from_slice(&(channels * 2).to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());

    for _ in 0..(silence_frames * usize::from(channels)) {
        buf.extend_from_slice(&0i16.to_le_bytes());
    }
    let chords = [
        [261.63, 329.63, 392.0],
        [293.66, 349.23, 440.0],
        [329.63, 392.0, 493.88],
        [220.0, 261.63, 329.63],
    ];
    for frame in 0..music_frames {
        let t = frame as f64 / f64::from(sample_rate);
        let c = chords[((t / 1.5) as usize) % chords.len()];
        let env = 0.7 + 0.3 * (std::f64::consts::TAU * 2.0 * t).sin();
        let raw = ((std::f64::consts::TAU * c[0] * t).sin() * 0.45
            + (std::f64::consts::TAU * c[1] * t).sin() * 0.35
            + (std::f64::consts::TAU * c[2] * t).sin() * 0.20)
            * env;
        let s = (raw.clamp(-1.0, 1.0) * 28000.0) as i16;
        buf.extend_from_slice(&s.to_le_bytes());
        buf.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, buf).unwrap();
}

#[tokio::test]
async fn acoustic_fingerprint_compute_duplicates_dismiss_and_safe_resolve() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("fp_music");
    std::fs::create_dir_all(&music_dir).unwrap();

    let wav_hi = music_dir.join("song_hires.wav");
    let wav_lo = music_dir.join("song_copy_48k.wav");
    write_test_wav_for_fingerprint(&wav_hi, 44_100, 12.0, 0.0);
    write_test_wav_for_fingerprint(&wav_lo, 48_000, 12.0, 0.3);

    // 写入两首内容字节不同但同旋律的测试音频
    let repo = melo::domain::library::repository::LibraryRepository::new(harness.settings.clone());
    let mut meta_hi = melo::domain::library::metadata::SongMetadata {
        title: "Morning Chord".to_string(),
        artist: Some("Melo Lab".to_string()),
        album: Some("Waveforms".to_string()),
        album_artist: None,
        year: Some(2026),
        track_no: Some(1),
        disc_no: Some(1),
        duration_seconds: Some(12.0),
        genre: None,
        lyrics: Some("la la".to_string()),
        lyrics_source_kind: melo::domain::library::metadata::LyricsSourceKind::Embedded,
        lyrics_format: Some("plain".to_string()),
        embedded_artwork: None,
        format: Some("flac".to_string()),
        bitrate: Some(980),
        sample_rate: Some(44_100),
        bit_depth: Some(24),
        channels: Some(2),
        acoustid_id: None,
        acoustid_fingerprint: None,
    };
    let keep_id = repo
        .upsert_song(&wav_hi, &meta_hi, None, None)
        .await
        .unwrap();

    meta_hi.title = "Morning Chord (MP3 Rip)".to_string();
    meta_hi.format = Some("mp3".to_string());
    meta_hi.bitrate = Some(192);
    meta_hi.bit_depth = None;
    meta_hi.lyrics = None;
    meta_hi.lyrics_source_kind = melo::domain::library::metadata::LyricsSourceKind::None;
    let dup_id = repo
        .upsert_song(&wav_lo, &meta_hi, None, None)
        .await
        .unwrap();

    // 1. 初始状态（显式开启只读保护）：2 首歌曲均缺声学指纹
    let mut ro_settings = harness.settings.clone();
    ro_settings.library.read_only = true;
    let app_ro = melo::daemon::app::test_router_with_settings(ro_settings).await;
    let status_resp = app_ro
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/fingerprints/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status_resp.status(), StatusCode::OK);
    let status_data = data_from_body(&to_bytes(status_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(status_data["coverage"]["total_songs"], 2);
    assert_eq!(status_data["coverage"]["missing_songs"], 2);

    // 2. 启动后台计算并轮询等待完成
    let compute_resp = app_ro
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/fingerprints/compute")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"force":false}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(compute_resp.status(), StatusCode::OK);

    let mut finished = false;
    for _ in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let poll = app_ro
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/library/fingerprints/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let d = data_from_body(&to_bytes(poll.into_body(), usize::MAX).await.unwrap());
        if !d["running"].as_bool().unwrap_or(true)
            && d["coverage"]["fingerprinted_songs"].as_u64() == Some(2)
        {
            finished = true;
            break;
        }
    }
    assert!(finished, "后台指纹计算应在 4 秒内完成全部 2 首测试曲目");

    // 3. 跨格式查重应命中 1 组 acoustic 重复，且推荐保留高规格无损曲目
    let dup_resp = app_ro
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/duplicates?min_similarity=0.80")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_resp.status(), StatusCode::OK);
    let dup_data = data_from_body(&to_bytes(dup_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(dup_data["total_groups"], 1);
    assert_eq!(dup_data["acoustic_groups"], 1);
    assert_eq!(dup_data["groups"][0]["match_kind"], "acoustic");
    assert_eq!(dup_data["groups"][0]["recommended_keep_song_id"], keep_id);

    // 4. 标记忽略 -> 默认查重隐藏 -> include_dismissed=true 可查回 -> 撤销忽略恢复
    let dismiss_resp = app_ro
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/duplicates/dismiss")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "song_ids": [keep_id, dup_id], "reason": "Live" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dismiss_resp.status(), StatusCode::OK);

    let after_dismiss = app_ro
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/library/duplicates?min_similarity=0.80")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let hidden_data = data_from_body(
        &to_bytes(after_dismiss.into_body(), usize::MAX)
            .await
            .unwrap(),
    );
    assert_eq!(hidden_data["total_groups"], 0);

    let undismiss_resp = app_ro
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/duplicates/undismiss")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "song_ids": [keep_id, dup_id] }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(undismiss_resp.status(), StatusCode::OK);

    // 5. 默认只读模式下拒绝移出文件，且原文件保持完好
    let blocked = app_ro
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/duplicates/resolve")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "keep_song_id": keep_id,
                        "remove_song_ids": [dup_id],
                        "merge_metadata": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
    assert!(wav_lo.exists(), "只读模式下绝不能移动或删除原音频文件");

    // 6. 非只读模式下：为副本补充收藏、评分、歌单条目与听歌流水，执行安全归并移入隔离回收站
    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    sqlx::query("UPDATE songs SET is_favorite = 1, rating = 9 WHERE id = ?")
        .bind(dup_id)
        .execute(&pool)
        .await
        .unwrap();
    let playlist_repo =
        melo::domain::playlist::repository::PlaylistRepository::new(harness.settings.clone());
    playlist_repo
        .create_static("DupMergeList", None)
        .await
        .unwrap();
    playlist_repo
        .add_songs("DupMergeList", &[dup_id])
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO play_events (song_id, song_title, started_at, ended_at, listened_seconds, effective_play)
         VALUES (?, 'Morning Chord (MP3 Rip)', '2026-12-30T10:00:00Z', '2026-12-30T10:00:12Z', 12.0, 1)",
    )
    .bind(dup_id)
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    let mut rw_settings = harness.settings.clone();
    rw_settings.library.read_only = false;
    let app_rw = melo::daemon::app::test_router_with_settings(rw_settings.clone()).await;

    let resolved = app_rw
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/duplicates/resolve")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "keep_song_id": keep_id,
                        "remove_song_ids": [dup_id],
                        "merge_metadata": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resolved.status(), StatusCode::OK);
    let res_data = data_from_body(&to_bytes(resolved.into_body(), usize::MAX).await.unwrap());
    assert_eq!(res_data["trashed_count"], 1);
    assert_eq!(res_data["merged_favorites"], true);
    assert_eq!(res_data["merged_rating"], 9);
    assert_eq!(res_data["moved_playlist_items"], 1);
    assert_eq!(res_data["moved_play_events"], 1);

    // 验证副本已安全移入隔离回收站且原路径已移出
    assert!(!wav_lo.exists());
    let trash_path = std::path::PathBuf::from(res_data["trash_paths"][0].as_str().unwrap());
    assert!(trash_path.exists(), "副本文件应安全存放在隔离回收站");

    // 验证保留曲目已继承收藏、评分、歌单条目与听歌流水
    let verify_pool = melo::core::db::connection::connect(&rw_settings)
        .await
        .unwrap();
    let (fav, rating): (i64, i64) =
        sqlx::query_as("SELECT is_favorite, rating FROM songs WHERE id = ?")
            .bind(keep_id)
            .fetch_one(&verify_pool)
            .await
            .unwrap();
    assert_eq!(fav, 1);
    assert_eq!(rating, 9);

    let moved_entries: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM playlist_entries WHERE song_id = ?")
            .bind(keep_id)
            .fetch_one(&verify_pool)
            .await
            .unwrap();
    assert_eq!(moved_entries, 1);

    let moved_events: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM play_events WHERE song_id = ?")
            .bind(keep_id)
            .fetch_one(&verify_pool)
            .await
            .unwrap();
    assert_eq!(moved_events, 1);
    verify_pool.close().await;
}

#[tokio::test]
async fn fingerprint_compute_prefers_embedded_acoustid_tag_without_decoding() {
    use lofty::config::WriteOptions;
    use lofty::prelude::*;
    use lofty::probe::Probe;
    use lofty::tag::Tag;

    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("tagged_fp_music");
    std::fs::create_dir_all(&music_dir).unwrap();

    // 复制短音频样本（< 2 秒，直接解码会被 Chromaprint 跳过），写入标准 ACOUSTID_* 标签
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("full_test.mp3");
    let tagged_mp3 = music_dir.join("with_acoustid_tag.mp3");
    std::fs::copy(&fixture, &tagged_mp3).unwrap();

    let raw_fp: Vec<u32> = (0u32..40)
        .map(|i| i.wrapping_mul(2_654_435_761) ^ 0x5A5A_1234)
        .collect();
    let encoded_fp = melo::domain::library::fingerprint::compress_chromaprint_base64(&raw_fp);

    {
        let mut tagged = Probe::open(&tagged_mp3).unwrap().read().unwrap();
        let tag_type = tagged.primary_tag_type();
        let tag = match tagged.primary_tag_mut() {
            Some(t) => t,
            None => {
                tagged.insert_tag(Tag::new(tag_type));
                tagged.primary_tag_mut().unwrap()
            }
        };
        tag.insert_text(ItemKey::AcoustId, "aid-embedded-001".to_string());
        tag.insert_text(ItemKey::AcoustIdFingerprint, encoded_fp.clone());
        tagged
            .save_to_path(&tagged_mp3, WriteOptions::default())
            .unwrap();
    }

    // 模拟升级前已入库的存量曲目（尚未写入 song_fingerprints）
    let repo = melo::domain::library::repository::LibraryRepository::new(harness.settings.clone());
    let meta = melo::domain::library::metadata::SongMetadata {
        title: "Pre-Tagged Song".to_string(),
        artist: Some("Tag Artist".to_string()),
        album: Some("Tag Album".to_string()),
        album_artist: None,
        year: Some(2026),
        track_no: Some(1),
        disc_no: Some(1),
        duration_seconds: Some(1.5),
        genre: None,
        lyrics: None,
        lyrics_source_kind: melo::domain::library::metadata::LyricsSourceKind::None,
        lyrics_format: None,
        embedded_artwork: None,
        format: Some("mp3".to_string()),
        bitrate: Some(128),
        sample_rate: Some(44_100),
        bit_depth: None,
        channels: Some(2),
        acoustid_id: None,
        acoustid_fingerprint: None,
    };
    repo.upsert_song(&tagged_mp3, &meta, None, None)
        .await
        .unwrap();

    // 触发补算（force=false）：应极速命中内嵌标签并计入 tag_source_songs，而非解码跳过
    let snap = melo::domain::library::fingerprint::run_fingerprint_compute_sync(
        &harness.settings,
        &melo::domain::library::fingerprint::FingerprintComputeOptions::default(),
    )
    .await
    .unwrap();
    assert_eq!(snap.computed, 1);
    assert_eq!(snap.skipped, 0);

    let coverage = melo::domain::library::fingerprint::get_fingerprint_coverage(&harness.settings)
        .await
        .unwrap();
    assert_eq!(coverage.fingerprinted_songs, 1);
    assert_eq!(coverage.tag_source_songs, 1);
    assert_eq!(coverage.computed_source_songs, 0);
    assert_eq!(coverage.acoustid_tagged_songs, 1);
}

#[tokio::test]
async fn duplicate_resolve_supports_multi_keep_and_auto_dismisses_kept_pairs() {
    let harness = melo::test_support::TestHarness::new().await;
    let music_dir = harness.root.path().join("multi_keep_music");
    std::fs::create_dir_all(&music_dir).unwrap();

    // 3 首完全相同的音频（模拟：原专辑 + 精选集 + 杂项多余副本）
    let p_album_a = music_dir.join("album_a.wav");
    let p_best_of = music_dir.join("best_of.wav");
    let p_extra = music_dir.join("extra_copy.wav");
    write_test_wav_for_fingerprint(&p_album_a, 44_100, 6.0, 0.0);
    std::fs::copy(&p_album_a, &p_best_of).unwrap();
    std::fs::copy(&p_album_a, &p_extra).unwrap();

    let repo = melo::domain::library::repository::LibraryRepository::new(harness.settings.clone());
    let mut meta = melo::domain::library::metadata::SongMetadata {
        title: "Same Song".to_string(),
        artist: Some("Artist A".to_string()),
        album: Some("Original Album".to_string()),
        album_artist: None,
        year: Some(2024),
        track_no: Some(1),
        disc_no: Some(1),
        duration_seconds: Some(6.0),
        genre: None,
        lyrics: None,
        lyrics_source_kind: melo::domain::library::metadata::LyricsSourceKind::None,
        lyrics_format: None,
        embedded_artwork: None,
        format: Some("flac".to_string()),
        bitrate: Some(900),
        sample_rate: Some(44_100),
        bit_depth: Some(16),
        channels: Some(2),
        acoustid_id: None,
        acoustid_fingerprint: None,
    };
    let id_album_a = repo
        .upsert_song(&p_album_a, &meta, None, None)
        .await
        .unwrap();
    meta.album = Some("Best Of".to_string());
    let id_best_of = repo
        .upsert_song(&p_best_of, &meta, None, None)
        .await
        .unwrap();
    meta.album = None;
    let id_extra = repo.upsert_song(&p_extra, &meta, None, None).await.unwrap();

    let mut rw_settings = harness.settings.clone();
    rw_settings.library.read_only = false;
    let app = melo::daemon::app::test_router_with_settings(rw_settings).await;

    // 保留原专辑与精选集 2 首，只移出 extra 1 首，并自动将共同保留的 2 首记为非重复
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/library/duplicates/resolve")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "keep_song_id": id_album_a,
                        "kept_song_ids": [id_album_a, id_best_of],
                        "remove_song_ids": [id_extra],
                        "merge_metadata": true,
                        "dismiss_kept_pairs": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let data = data_from_body(&to_bytes(resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(data["trashed_count"], 1);
    assert_eq!(data["dismissed_kept_pairs"], 1);
    assert!(p_album_a.exists());
    assert!(p_best_of.exists());
    assert!(!p_extra.exists());

    // 再次查重时，共同保留的 2 首不再重复弹出
    let dup_after = app
        .oneshot(
            Request::builder()
                .uri("/api/library/duplicates")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup_after.status(), StatusCode::OK);
    let report = data_from_body(&to_bytes(dup_after.into_body(), usize::MAX).await.unwrap());
    assert_eq!(report["total_groups"], 0);
    assert_eq!(report["dismissed_pairs_count"], 1);
}

#[tokio::test]
async fn system_runtime_config_api_updates_merges_and_resets() {
    let harness = melo::test_support::TestHarness::new().await;
    let mut settings = harness.settings.clone();
    settings.library.read_only = true;
    settings.library.scan_concurrency = 3;
    let app = melo::daemon::app::test_router_with_settings(settings).await;

    // 1. GET /api/system/runtime-config 返回路径摘要与初始 config_file 来源
    let get_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/runtime-config")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    let initial = data_from_body(&to_bytes(get_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(initial["default_read_only"], true);
    assert_eq!(initial["default_read_only_source"], "config_file");
    assert_eq!(initial["scan_concurrency"], 3);
    assert!(initial["paths"]["config_path"].as_str().is_some());
    assert!(initial["paths"]["database_path"].as_str().is_some());

    // 2. PUT /api/system/runtime-config 写入 SQLite 运行态覆盖
    let put_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/system/runtime-config")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "default_read_only": false,
                        "scan_on_startup": true,
                        "scan_interval_minutes": 45,
                        "scan_concurrency": 6,
                        "sidecar_priority": "embedded_first"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put_resp.status(), StatusCode::OK);
    let updated = data_from_body(&to_bytes(put_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(updated["default_read_only"], false);
    assert_eq!(updated["default_read_only_source"], "sqlite");
    assert_eq!(updated["scan_interval_minutes"], 45);
    assert_eq!(updated["scan_concurrency"], 6);
    assert_eq!(updated["sidecar_priority"], "embedded_first");
    assert_eq!(updated["has_runtime_overrides"], true);

    // 3. GET /api/system/config 自动合并运行态有效值并暴露 runtime_paths / runtime_settings
    let full_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/system/config")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(full_resp.status(), StatusCode::OK);
    let full = data_from_body(&to_bytes(full_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(full["library"]["read_only"], false);
    assert_eq!(full["library"]["scan_interval_minutes"], 45);
    assert_eq!(full["library"]["scan_concurrency"], 6);
    assert_eq!(full["library"]["sidecar_priority"], "embedded_first");
    assert!(full["runtime_paths"]["config_path"].as_str().is_some());

    // 4. reset_to_file = true 恢复回落 config.toml 默认值
    let reset_resp = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/system/runtime-config")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"reset_to_file":true}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reset_resp.status(), StatusCode::OK);
    let reset = data_from_body(&to_bytes(reset_resp.into_body(), usize::MAX).await.unwrap());
    assert_eq!(reset["default_read_only"], true);
    assert_eq!(reset["default_read_only_source"], "config_file");
    assert_eq!(reset["has_runtime_overrides"], false);
}
