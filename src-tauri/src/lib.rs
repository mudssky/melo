//! Melo 桌面壳：WebView 加载 `apps/web`，并在进程生命周期内托管 melo daemon sidecar。
//!
//! 若 `127.0.0.1:38123` 已有 daemon，则复用该实例、不二次 spawn，避免抢端口/写同一 DB。

use std::net::TcpStream;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent, State};
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::{CommandChild, CommandEvent};

/// 默认 daemon 监听地址（与 melo 配置 / 前端 DEFAULT_MELO_BASE_URL 对齐）。
const DEFAULT_DAEMON_BASE_URL: &str = "http://127.0.0.1:38123";
/// 默认健康检查端口。
const DEFAULT_DAEMON_PORT: u16 = 38123;
/// 等待 daemon 就绪的最大轮询次数。
const READY_POLL_ATTEMPTS: u32 = 50;
/// 每次健康检查间隔。
const READY_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// 托管 sidecar 子进程与解析到的 base URL。
struct DaemonState {
    /// sidecar 子进程句柄；`None` 表示未启动、已退出，或复用了外部 daemon。
    child: Mutex<Option<CommandChild>>,
    /// 前端应连接的 daemon base URL。
    base_url: Mutex<String>,
    /// 是否由本壳 spawn 了 sidecar（仅此时退出时 shutdown/kill）。
    owns_sidecar: Mutex<bool>,
}

/// 判断本机端口是否已有进程在听。
///
/// # 参数
/// - `port`：端口
///
/// # 返回值
/// - `bool`：可 TCP 连接则为 true
fn is_port_open(port: u16) -> bool {
    let addr = format!("127.0.0.1:{port}");
    TcpStream::connect(addr).is_ok()
}

/// 返回当前 daemon 的 base URL，供前端 invoke 查询。
///
/// # 参数
/// - `state`：应用内托管的 daemon 状态
///
/// # 返回值
/// - `String`：形如 `http://127.0.0.1:38123` 的 base URL
#[tauri::command]
fn daemon_base_url(state: State<'_, DaemonState>) -> String {
    state
        .base_url
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_else(|_| DEFAULT_DAEMON_BASE_URL.to_string())
}

/// 启动 melo daemon sidecar，或复用已在听的 loopback 实例。
///
/// # 参数
/// - `app`：Tauri 应用句柄，用于解析 sidecar 二进制与插件
/// - `state`：daemon 状态容器
///
/// # 返回值
/// - `Result<(), String>`：成功时 Ok；失败时返回可读错误
fn start_daemon_sidecar(app: &AppHandle, state: &DaemonState) -> Result<(), String> {
    // 端口已被占用：复用外部/已有 daemon，避免双写 SQLite
    if is_port_open(DEFAULT_DAEMON_PORT) {
        let mut base = state
            .base_url
            .lock()
            .map_err(|_| "daemon base_url lock poisoned".to_string())?;
        *base = DEFAULT_DAEMON_BASE_URL.to_string();
        if let Ok(mut owns) = state.owns_sidecar.lock() {
            *owns = false;
        }
        log::info!(
            "reusing existing melo daemon at {DEFAULT_DAEMON_BASE_URL} (port {DEFAULT_DAEMON_PORT} busy); not spawning sidecar"
        );
        return Ok(());
    }

    let shell = app.shell();
    let command = shell
        .sidecar("melo")
        .map_err(|err| format!("resolve melo sidecar failed: {err}"))?
        // 前台托管模式：跟随 app 生命周期，退出时由壳负责 kill
        .args(["daemon", "run"])
        // 固定首选端口，与前端默认 baseUrl 一致
        .env("MELO_BASE_URL", DEFAULT_DAEMON_BASE_URL);

    let (mut rx, child) = command
        .spawn()
        .map_err(|err| format!("spawn melo sidecar failed: {err}"))?;

    {
        let mut guard = state
            .child
            .lock()
            .map_err(|_| "daemon child lock poisoned".to_string())?;
        *guard = Some(child);
    }
    if let Ok(mut owns) = state.owns_sidecar.lock() {
        *owns = true;
    }

    // 后台转发 sidecar 日志，避免管道阻塞导致子进程挂起
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                CommandEvent::Stdout(line) => {
                    log::info!("[melo-sidecar] {}", String::from_utf8_lossy(&line));
                }
                CommandEvent::Stderr(line) => {
                    log::warn!("[melo-sidecar] {}", String::from_utf8_lossy(&line));
                }
                CommandEvent::Error(err) => {
                    log::error!("[melo-sidecar] error: {err}");
                }
                CommandEvent::Terminated(payload) => {
                    log::info!(
                        "[melo-sidecar] terminated code={:?} signal={:?}",
                        payload.code,
                        payload.signal
                    );
                    break;
                }
                _ => {}
            }
        }
    });

    if wait_for_daemon_ready(DEFAULT_DAEMON_PORT) {
        let mut guard = state
            .base_url
            .lock()
            .map_err(|_| "daemon base_url lock poisoned".to_string())?;
        *guard = DEFAULT_DAEMON_BASE_URL.to_string();
        log::info!("melo sidecar ready at {DEFAULT_DAEMON_BASE_URL}");
    } else {
        log::warn!(
            "melo sidecar did not become ready on port {DEFAULT_DAEMON_PORT}; frontend may need manual baseUrl in Settings"
        );
    }

    Ok(())
}

/// 轮询本地端口，直到 daemon 接受 TCP 连接或超时。
///
/// # 参数
/// - `port`：待探测端口
///
/// # 返回值
/// - `bool`：就绪为 true，超时为 false
fn wait_for_daemon_ready(port: u16) -> bool {
    for _ in 0..READY_POLL_ATTEMPTS {
        if is_port_open(port) {
            return true;
        }
        thread::sleep(READY_POLL_INTERVAL);
    }
    false
}

/// 尝试优雅关闭本壳托管的 sidecar；复用外部 daemon 时不发 shutdown。
///
/// # 参数
/// - `state`：daemon 状态容器
///
/// # 返回值
/// - 无
fn stop_daemon_sidecar(state: &DaemonState) {
    let owns = state.owns_sidecar.lock().ok().map(|g| *g).unwrap_or(false);
    if !owns {
        log::info!("desktop shell does not own sidecar; skip shutdown/kill");
        return;
    }

    // 优先走 HTTP shutdown，给 daemon 落盘会话的机会
    let base_url = state
        .base_url
        .lock()
        .ok()
        .map(|guard| guard.clone())
        .unwrap_or_else(|| DEFAULT_DAEMON_BASE_URL.to_string());
    let _ = request_daemon_shutdown(&base_url);

    if let Ok(mut guard) = state.child.lock() {
        if let Some(child) = guard.take() {
            if let Err(err) = child.kill() {
                log::warn!("kill melo sidecar failed: {err}");
            } else {
                log::info!("melo sidecar stopped");
            }
        }
    }
    if let Ok(mut owns_guard) = state.owns_sidecar.lock() {
        *owns_guard = false;
    }
}

/// 向 daemon 发送优雅退出请求（best-effort，不阻塞太久）。
///
/// # 参数
/// - `base_url`：daemon base URL
///
/// # 返回值
/// - `Result<(), String>`：请求是否发出（不保证 daemon 已退出）
fn request_daemon_shutdown(base_url: &str) -> Result<(), String> {
    let url = format!("{}/api/system/shutdown", base_url.trim_end_matches('/'));
    // 使用系统 curl 做 best-effort POST，避免再拉一套 HTTP 客户端依赖
    let status = std::process::Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--max-time",
            "1",
            "-X",
            "POST",
            &url,
        ])
        .status()
        .map_err(|err| format!("shutdown request failed: {err}"))?;
    if status.success() {
        thread::sleep(Duration::from_millis(200));
        Ok(())
    } else {
        Err(format!("shutdown request exit status: {status}"))
    }
}

/// 启动 Tauri 桌面应用。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - 无（进程级运行；失败时 panic）
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let daemon_state = DaemonState {
        child: Mutex::new(None),
        base_url: Mutex::new(DEFAULT_DAEMON_BASE_URL.to_string()),
        owns_sidecar: Mutex::new(false),
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(daemon_state)
        .invoke_handler(tauri::generate_handler![daemon_base_url])
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }

            let handle = app.handle().clone();
            let state = handle.state::<DaemonState>();
            if let Err(err) = start_daemon_sidecar(&handle, state.inner()) {
                log::error!("failed to start melo sidecar: {err}");
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
            if let Some(state) = app_handle.try_state::<DaemonState>() {
                stop_daemon_sidecar(state.inner());
            }
        }
    });
}
