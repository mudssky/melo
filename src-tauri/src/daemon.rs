//! 本机 `melo daemon` sidecar 生命周期托管（启动、端口复用、纯 Rust TCP 优雅关闭）。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::{CommandChild, CommandEvent};

use crate::config::ConnectionMode;

#[cfg(test)]
mod tests;

/// 默认 daemon 监听地址（与 melo 配置 / 前端 DEFAULT_MELO_BASE_URL 对齐）。
pub const DEFAULT_DAEMON_BASE_URL: &str = "http://127.0.0.1:38123";
/// 默认健康检查端口。
pub const DEFAULT_DAEMON_PORT: u16 = 38123;
/// 等待 daemon 就绪的最大轮询次数。
const READY_POLL_ATTEMPTS: u32 = 50;
/// 每次健康检查间隔。
const READY_POLL_INTERVAL: Duration = Duration::from_millis(100);
/// 优雅关闭 HTTP 请求超时。
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(1);

/// 供前端强类型读取的本机 daemon sidecar 运行状态快照。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct DaemonSidecarStatus {
    /// 当前本机 daemon 基础地址（如 `http://127.0.0.1:38123`）。
    pub base_url: String,
    /// 当前端口是否可连通。
    pub running: bool,
    /// 是否由桌面壳自行拉起并托管生命周期（复用外部实例时为 `false`）。
    pub owns_sidecar: bool,
    /// 监听端口。
    pub port: u16,
}

/// 托管 sidecar 子进程与解析到的 base URL。
pub struct DaemonState {
    /// sidecar 子进程句柄；`None` 表示未启动、已退出，或复用了外部 daemon。
    child: Mutex<Option<CommandChild>>,
    /// 前端应连接的 daemon base URL。
    base_url: Mutex<String>,
    /// 是否由本壳 spawn 了 sidecar（仅此时退出时 shutdown/kill）。
    owns_sidecar: Mutex<bool>,
}

impl Default for DaemonState {
    fn default() -> Self {
        Self::new()
    }
}

impl DaemonState {
    /// 构造默认未启动状态的 daemon 托管容器。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：初始状态容器
    pub fn new() -> Self {
        Self {
            child: Mutex::new(None),
            base_url: Mutex::new(DEFAULT_DAEMON_BASE_URL.to_string()),
            owns_sidecar: Mutex::new(false),
        }
    }

    /// 读取当前记录的 daemon base URL。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `String`：形如 `http://127.0.0.1:38123` 的基础地址
    pub fn base_url(&self) -> String {
        self.base_url
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_else(|_| DEFAULT_DAEMON_BASE_URL.to_string())
    }

    /// 返回当前 sidecar 状态快照（包含端口实测连通性）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `DaemonSidecarStatus`：运行态快照
    pub fn status(&self) -> DaemonSidecarStatus {
        let base_url = self.base_url();
        let port = parse_loopback_port(&base_url).unwrap_or(DEFAULT_DAEMON_PORT);
        let owns_sidecar = self.owns_sidecar.lock().map(|g| *g).unwrap_or(false);
        DaemonSidecarStatus {
            base_url,
            running: is_port_open(port),
            owns_sidecar,
            port,
        }
    }
}

/// 从 `http://127.0.0.1:<port>` 解析端口号。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
///
/// # 返回值
/// - `Option<u16>`：成功时返回端口号
pub fn parse_loopback_port(base_url: &str) -> Option<u16> {
    let stripped = base_url
        .trim()
        .strip_prefix("http://")
        .or_else(|| base_url.trim().strip_prefix("https://"))?;
    let host_port = stripped.split('/').next()?;
    let (_, port_str) = host_port.rsplit_once(':')?;
    port_str.parse::<u16>().ok()
}

/// 判断本机 loopback 端口是否已有进程在听。
///
/// # 参数
/// - `port`：端口号
///
/// # 返回值
/// - `bool`：可 TCP 连接则为 true
pub fn is_port_open(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

/// 判断给定连接模式下是否需要运行本机托管的 `melo daemon` sidecar。
///
/// 远端模式下曲库、播放与离线缓存池均独立于本机 daemon，无需常驻空跑本机 sidecar。
///
/// # 参数
/// - `mode`：当前桌面端连接模式
///
/// # 返回值
/// - `bool`：仅本机独立模式返回 `true`
pub fn should_run_local_sidecar(mode: ConnectionMode) -> bool {
    mode == ConnectionMode::Local
}

/// 按目标连接模式按需启停本机 sidecar：
/// - `Local`：按需启动或复用本机 sidecar；
/// - `Remote`：若本机 sidecar 由本壳托管启动，则优雅关闭释放内存与端口（外部 daemon 保持不动）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `state`：daemon 状态容器
/// - `mode`：目标连接模式
///
/// # 返回值
/// - `Result<(), String>`：同步完成返回 `Ok(())`
pub fn sync_sidecar_for_mode(
    app: &AppHandle,
    state: &DaemonState,
    mode: ConnectionMode,
) -> Result<(), String> {
    if should_run_local_sidecar(mode) {
        start_daemon_sidecar(app, state)
    } else {
        stop_daemon_sidecar(state);
        Ok(())
    }
}

/// 启动 melo daemon sidecar，或复用已在听的 loopback 实例。
///
/// # 参数
/// - `app`：Tauri 应用句柄，用于解析 sidecar 二进制与插件
/// - `state`：daemon 状态容器
///
/// # 返回值
/// - `Result<(), String>`：成功时 Ok；失败时返回可读错误
pub fn start_daemon_sidecar(app: &AppHandle, state: &DaemonState) -> Result<(), String> {
    let already_owned = state.owns_sidecar.lock().map(|g| *g).unwrap_or(false);
    // 端口已被占用：若本壳已托管则保持所有权；否则复用外部/已有 daemon，避免双写 SQLite
    if is_port_open(DEFAULT_DAEMON_PORT) {
        let mut base = state
            .base_url
            .lock()
            .map_err(|_| "daemon base_url lock poisoned".to_string())?;
        *base = DEFAULT_DAEMON_BASE_URL.to_string();
        if !already_owned {
            if let Ok(mut owns) = state.owns_sidecar.lock() {
                *owns = false;
            }
            log::info!(
                "reusing existing melo daemon at {DEFAULT_DAEMON_BASE_URL} (port {DEFAULT_DAEMON_PORT} busy); not spawning sidecar"
            );
        }
        return Ok(());
    }

    let shell = app.shell();
    let command = shell
        .sidecar("melo")
        .map_err(|err| format!("resolve melo sidecar failed: {err}"))?
        // 前台托管模式：跟随 app 生命周期，退出时由壳负责优雅关闭
        .args(["daemon", "run"])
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
pub fn stop_daemon_sidecar(state: &DaemonState) {
    let owns = state.owns_sidecar.lock().ok().map(|g| *g).unwrap_or(false);
    if !owns {
        log::info!("desktop shell does not own sidecar; skip shutdown/kill");
        return;
    }

    // 优先走纯 Rust HTTP/1.1 shutdown 请求，给 daemon 落盘会话的机会（不依赖外部 curl）
    let base_url = state.base_url();
    let _ = request_daemon_shutdown(&base_url);

    if let Ok(mut guard) = state.child.lock()
        && let Some(child) = guard.take()
    {
        if let Err(err) = child.kill() {
            log::warn!("kill melo sidecar failed: {err}");
        } else {
            log::info!("melo sidecar stopped");
        }
    }
    if let Ok(mut owns_guard) = state.owns_sidecar.lock() {
        *owns_guard = false;
    }
}

/// 使用原生 `TcpStream` 向本机 loopback daemon 发送 `POST /api/system/shutdown`（零外部工具依赖，跨平台稳定）。
///
/// # 参数
/// - `base_url`：本机 daemon base URL（如 `http://127.0.0.1:38123`）
///
/// # 返回值
/// - `Result<(), String>`：请求已发送且服务端返回 2xx 时返回 `Ok(())`
pub fn request_daemon_shutdown(base_url: &str) -> Result<(), String> {
    let port = parse_loopback_port(base_url).unwrap_or(DEFAULT_DAEMON_PORT);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, SHUTDOWN_TIMEOUT)
        .map_err(|err| format!("connect daemon for shutdown failed: {err}"))?;
    let _ = stream.set_read_timeout(Some(SHUTDOWN_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SHUTDOWN_TIMEOUT));
    let req = format!(
        "POST /api/system/shutdown HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|err| format!("write shutdown request failed: {err}"))?;
    let mut buf = [0u8; 64];
    let n = stream.read(&mut buf).unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);
    if head.starts_with("HTTP/1.1 2") || head.starts_with("HTTP/1.0 2") {
        thread::sleep(Duration::from_millis(180));
        Ok(())
    } else {
        Err(format!("unexpected shutdown response: {head}"))
    }
}
