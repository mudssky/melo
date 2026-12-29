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
