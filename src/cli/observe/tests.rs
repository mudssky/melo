use std::ffi::{OsStr, OsString};
use std::sync::LazyLock;
use std::time::Duration;

use tokio::sync::Mutex;

use crate::cli::observe::{ObservedDaemon, observe_read_only_daemon};

static ENV_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

struct EnvVarGuard {
    key: &'static str,
    original: Option<OsString>,
}

impl EnvVarGuard {
    /// 临时设置一个环境变量，并在 guard 销毁时恢复原值。
    ///
    /// # 参数
    /// - `key`：环境变量名
    /// - `value`：临时值
    ///
    /// # 返回值
    /// - `Self`：用于恢复环境变量的 guard
    fn set(key: &'static str, value: impl AsRef<OsStr>) -> Self {
        let original = std::env::var_os(key);
        // 测试通过全局锁串行化环境变量访问，这里集中包住 Rust 2024 的进程级可变环境操作。
        unsafe {
            std::env::set_var(key, value.as_ref());
        }
        Self { key, original }
    }
}

impl Drop for EnvVarGuard {
    /// 恢复环境变量的原始值，避免测试之间相互污染。
    ///
    /// # 参数
    /// - `self`：当前 guard
    ///
    /// # 返回值
    /// - 无
    fn drop(&mut self) {
        if let Some(original) = &self.original {
            // 测试通过全局锁串行化环境变量访问，这里集中包住 Rust 2024 的进程级可变环境操作。
            unsafe {
                std::env::set_var(self.key, original);
            }
        } else {
            // 测试通过全局锁串行化环境变量访问，这里集中包住 Rust 2024 的进程级可变环境操作。
            unsafe {
                std::env::remove_var(self.key);
            }
        }
    }
}

/// 启动一个只接受连接但永远不返回 HTTP 响应的监听器。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `(String, tokio::task::JoinHandle<()>)`：监听地址和后台任务句柄
async fn spawn_hanging_http_listener() -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (_stream, _) = listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(10)).await;
    });

    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn observe_read_only_daemon_returns_unavailable_when_health_probe_times_out() {
    let _env_guard = ENV_LOCK.lock().await;
    let (base_url, handle) = spawn_hanging_http_listener().await;
    let _base_url_guard = EnvVarGuard::set("MELO_BASE_URL", &base_url);

    let result =
        tokio::time::timeout(Duration::from_millis(1200), observe_read_only_daemon()).await;

    handle.abort();

    let observed = result.expect("health 探测应该在超时内返回").unwrap();
    assert!(matches!(observed, ObservedDaemon::Unavailable { .. }));
}

#[tokio::test]
async fn observe_read_only_daemon_auto_authenticates_and_allows_slow_queries_and_friendly_404() {
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::get;
    use axum::{Json, Router};

    let _env_guard = ENV_LOCK.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let expected_bearer = "local-discovery-pass".to_string();

    let app = Router::new()
        .route(
            "/api/system/health",
            get(
                |State(expected): State<String>, headers: HeaderMap| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    if auth != format!("Bearer {expected}") {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(serde_json::json!({ "code": 401, "msg": "unauthorized" })),
                        );
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "code": 0,
                            "msg": "ok",
                            "data": {
                                "status": "ok",
                                "instance_id": "test-inst",
                                "version": "2.4.0",
                                "uptime_seconds": 1,
                                "db_ok": true,
                                "scanning": false
                            }
                        })),
                    )
                },
            ),
        )
        .route(
            "/api/slow-read",
            get(
                |State(expected): State<String>, headers: HeaderMap| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    if auth != format!("Bearer {expected}") {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(serde_json::json!({ "code": 401, "msg": "unauthorized" })),
                        );
                    }
                    // 故意超过 500ms 探活超时，验证返回的正式客户端不会被 500ms 截断
                    tokio::time::sleep(Duration::from_millis(650)).await;
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "code": 0,
                            "msg": "ok",
                            "data": { "ok": true }
                        })),
                    )
                },
            ),
        )
        .with_state(expected_bearer.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let _state_guard = EnvVarGuard::set("MELO_DAEMON_STATE_FILE", temp.path());
    let _url_guard = EnvVarGuard::set("MELO_BASE_URL", "");
    let _tok_guard = EnvVarGuard::set("MELO_API_TOKEN", "");
    unsafe {
        std::env::remove_var("MELO_BASE_URL");
        std::env::remove_var("MELO_API_TOKEN");
    }

    crate::daemon::registry::store_registration_to(
        &temp.path().join("daemon.json"),
        &crate::daemon::registry::DaemonRegistration {
            instance_id: "test-inst".to_string(),
            base_url: base_url.clone(),
            pid: std::process::id(),
            started_at: "2026-12-31T00:00:00Z".to_string(),
            version: "2.4.0".to_string(),
            backend: "native".to_string(),
            host: addr.ip().to_string(),
            port: addr.port(),
            log_path: temp
                .path()
                .join("daemon.log")
                .to_string_lossy()
                .into_owned(),
            data_dir: Some(temp.path().to_string_lossy().into_owned()),
            api_token: Some(expected_bearer),
        },
    )
    .await
    .unwrap();

    let observed = observe_read_only_daemon().await.unwrap();
    let ObservedDaemon::Running { client, .. } = observed else {
        panic!("expected daemon to be discovered and authenticated automatically");
    };

    let slow: serde_json::Value = client.get_json("/api/slow-read").await.unwrap();
    assert_eq!(slow["ok"], true);

    let err = client
        .get_json::<serde_json::Value>("/api/nonexistent-endpoint")
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("HTTP 404"), "err={err}");
    assert!(err.contains(&base_url), "err={err}");
    assert!(err.contains("older version"), "err={err}");

    server.abort();
}
