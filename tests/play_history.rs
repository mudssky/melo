use melo::domain::library::play_history::PlayHistoryRepository;

/// 按标题读取测试库中的 song id。
async fn song_id_by_title(harness: &melo::test_support::TestHarness, title: &str) -> i64 {
    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    sqlx::query_scalar("SELECT id FROM songs WHERE title = ?")
        .bind(title)
        .fetch_one(&pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn play_history_upserts_same_song_and_orders_recent() {
    let harness = melo::test_support::TestHarness::new().await;
    let repo = PlayHistoryRepository::new(harness.settings.clone());

    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;
    harness
        .seed_song("I beg you", "Aimer", "Penny Rain", 2019)
        .await;
    harness
        .seed_song("Blue Bird", "Ikimono-gakari", "Blue Bird", 2008)
        .await;
    let a = song_id_by_title(&harness, "Brave Shine").await;
    let b = song_id_by_title(&harness, "I beg you").await;
    let c = song_id_by_title(&harness, "Blue Bird").await;

    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    repo.touch_play(a, Some("player")).await.unwrap();
    sqlx::query("UPDATE play_history SET played_at = '100' WHERE song_id = ?")
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();
    repo.touch_play(b, Some("player")).await.unwrap();
    sqlx::query("UPDATE play_history SET played_at = '200' WHERE song_id = ?")
        .bind(b)
        .execute(&pool)
        .await
        .unwrap();
    repo.touch_play(c, Some("player")).await.unwrap();
    sqlx::query("UPDATE play_history SET played_at = '300' WHERE song_id = ?")
        .bind(c)
        .execute(&pool)
        .await
        .unwrap();
    repo.touch_play(a, Some("player")).await.unwrap();
    sqlx::query("UPDATE play_history SET played_at = '400' WHERE song_id = ?")
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(repo.count().await.unwrap(), 3);
    let recent = repo.list_recent(10).await.unwrap();
    assert_eq!(recent.len(), 3);
    assert_eq!(recent[0].song_id, a);
    assert_eq!(recent[0].title, "Brave Shine");
    assert_eq!(recent[1].song_id, c);
    assert_eq!(recent[2].song_id, b);
}

#[tokio::test]
async fn play_history_prunes_oldest_when_over_limit() {
    let harness = melo::test_support::TestHarness::new().await;
    let repo = PlayHistoryRepository::new(harness.settings.clone());

    let pool = melo::core::db::connection::connect(&harness.settings)
        .await
        .unwrap();
    for i in 0..5 {
        harness
            .seed_song(&format!("T{i}"), "Artist", "Album", 2000)
            .await;
        let id = song_id_by_title(&harness, &format!("T{i}")).await;
        sqlx::query("INSERT INTO play_history (song_id, played_at, source) VALUES (?, ?, NULL)")
            .bind(id)
            .bind(format!("{}", 1000 + i))
            .execute(&pool)
            .await
            .unwrap();
    }

    let last = song_id_by_title(&harness, "T4").await;
    repo.touch_play(last, Some("player")).await.unwrap();
    assert_eq!(repo.count().await.unwrap(), 5);
    repo.prune_to(3).await.unwrap();
    assert_eq!(repo.count().await.unwrap(), 3);
    let recent = repo.list_recent(10).await.unwrap();
    assert_eq!(recent.len(), 3);
    assert_eq!(recent[0].song_id, last);

    // 级联：删歌后历史消失
    sqlx::query("DELETE FROM songs WHERE title = 'T4'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(repo.count().await.unwrap(), 2);
}

#[tokio::test]
async fn play_history_api_lists_recent() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let harness = melo::test_support::TestHarness::new().await;
    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;
    let repo = PlayHistoryRepository::new(harness.settings.clone());
    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;
    let song_id = song_id_by_title(&harness, "Brave Shine").await;
    repo.touch_play(song_id, Some("player")).await.unwrap();

    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/library/recent?limit=10")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["code"], 0);
    assert_eq!(json["data"]["items"][0]["song_id"], song_id);
    assert_eq!(json["data"]["items"][0]["title"], "Brave Shine");
}
