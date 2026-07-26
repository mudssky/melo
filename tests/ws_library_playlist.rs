use axum::body::Body;
use axum::http::{Request, StatusCode};
use futures_util::StreamExt;
use futures_util::stream::SplitStream;
use melo::test_support::TestHarness;
use tokio::net::TcpListener;
use tokio::time::{Duration, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tower::ServiceExt;

type TestWsReader = SplitStream<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
>;

/// 启动临时 HTTP 测试服务器。
///
/// # 参数
/// - `app`：待启动的 Axum 路由
///
/// # 返回值
/// - `String`：可访问基地址
async fn spawn_test_server(app: axum::Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// 连接测试用 WebSocket 并返回读端。
///
/// # 参数
/// - `url`：目标 WebSocket 地址
///
/// # 返回值
/// - `TestWsReader`：WebSocket 读端
async fn connect_ws_reader(url: &str) -> TestWsReader {
    let (stream, response) = connect_async(url).await.unwrap();
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    let (_sink, reader) = stream.split();
    reader
}

/// 读取下一条 WebSocket JSON 消息。
///
/// # 参数
/// - `stream`：WebSocket 读端
///
/// # 返回值
/// - `serde_json::Value`：解析后的 JSON 负载
async fn next_ws_json(stream: &mut TestWsReader) -> serde_json::Value {
    let message = timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("等待 WS 消息超时")
        .expect("WS 流已关闭")
        .expect("读取 WS 消息失败");
    match message {
        Message::Text(text) => serde_json::from_str(&text).expect("WS 文本必须是 JSON"),
        other => panic!("期望文本消息，收到: {other:?}"),
    }
}

#[tokio::test]
async fn library_ws_receives_scan_completed() {
    let harness = TestHarness::new().await;
    let music_dir = harness.root.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    std::fs::write(music_dir.join("a.mp3"), b"fake-audio").unwrap();
    std::fs::write(music_dir.join("b.flac"), b"fake-audio").unwrap();

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;
    let base_url = spawn_test_server(app.clone()).await;
    let ws_url = base_url.replace("http://", "ws://") + "/api/ws/library";
    let mut stream = connect_ws_reader(&ws_url).await;

    // 给升级与订阅一点时间，避免竞态丢事件。
    tokio::time::sleep(Duration::from_millis(50)).await;

    let scan = app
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
    assert_eq!(scan.status(), StatusCode::OK);

    let event = next_ws_json(&mut stream).await;
    assert_eq!(event["type"], "scan_completed");
    assert_eq!(event["queued_count"], 2);
    assert_eq!(
        event["source_label"].as_str().unwrap(),
        music_dir.to_string_lossy().as_ref()
    );
}

#[tokio::test]
async fn playlist_ws_receives_mutation_events() {
    let harness = TestHarness::new().await;
    harness
        .seed_song("Brave Shine", "Aimer", "Brave Shine", 2015)
        .await;

    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;
    let base_url = spawn_test_server(app.clone()).await;
    let ws_url = base_url.replace("http://", "ws://") + "/api/ws/playlists";
    let mut stream = connect_ws_reader(&ws_url).await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let create = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Favorites"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::OK);

    let created = next_ws_json(&mut stream).await;
    assert_eq!(created["type"], "playlist_mutated");
    assert_eq!(created["name"], "Favorites");
    assert_eq!(created["kind"], "static");
    assert_eq!(created["action"], "created");

    let add = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists/Favorites/add")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"song_ids":[1]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add.status(), StatusCode::OK);

    let added = next_ws_json(&mut stream).await;
    assert_eq!(added["type"], "playlist_mutated");
    assert_eq!(added["action"], "added");
    assert_eq!(added["name"], "Favorites");
}

#[tokio::test]
async fn library_and_playlist_ws_upgrade_without_subscribers_cost() {
    // 无订阅方时关键写仍应成功（broadcast 丢弃）。
    let harness = TestHarness::new().await;
    harness
        .seed_song("I beg you", "Aimer", "Penny Rain", 2019)
        .await;
    let app = melo::daemon::app::test_router_with_settings(harness.settings.clone()).await;

    let create = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/playlists")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Quiet"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::OK);

    let music_dir = harness.root.path().join("empty-scan");
    std::fs::create_dir_all(&music_dir).unwrap();
    let scan = app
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
    assert_eq!(scan.status(), StatusCode::OK);
}
