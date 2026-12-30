use futures_util::StreamExt;
use serde_json::Value;
use std::io::{self, Write};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::cli::observe::{ObservedDaemon, observe_read_only_daemon, print_unavailable_and_error};
use crate::cli::output::daemon_unavailable_error;
use crate::core::error::{MeloError, MeloResult};

/// 可订阅的事件流种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEventKind {
    /// `/api/ws/library`
    Library,
    /// `/api/ws/playlists`
    Playlists,
    /// `/api/ws/player`
    Player,
}

impl WatchEventKind {
    /// 返回稳定 stream 字段名。
    ///
    /// # 参数
    /// - `self`：事件种类
    ///
    /// # 返回值
    /// - `&'static str`：`library` / `playlists` / `player`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Playlists => "playlists",
            Self::Player => "player",
        }
    }

    /// 返回相对 HTTP base 的 WS 路径。
    ///
    /// # 参数
    /// - `self`：事件种类
    ///
    /// # 返回值
    /// - `&'static str`：WS path
    pub fn ws_path(self) -> &'static str {
        match self {
            Self::Library => "/api/ws/library",
            Self::Playlists => "/api/ws/playlists",
            Self::Player => "/api/ws/player",
        }
    }
}

/// 解析 `--events` 列表；非法 kind 返回 usage 风格错误。
///
/// # 参数
/// - `raw`：原始 kind 字符串切片
///
/// # 返回值
/// - `MeloResult<Vec<WatchEventKind>>`：去重后的 kind 列表
pub fn parse_event_kinds(raw: &[String]) -> MeloResult<Vec<WatchEventKind>> {
    if raw.is_empty() {
        return Err(MeloError::Message(
            "missing_watch_events: specify --events library,playlists[,player]".to_string(),
        ));
    }

    let mut kinds = Vec::new();
    for item in raw {
        for part in item.split(',') {
            let kind = match part.trim().to_ascii_lowercase().as_str() {
                "" => continue,
                "library" | "lib" => WatchEventKind::Library,
                "playlists" | "playlist" => WatchEventKind::Playlists,
                "player" => WatchEventKind::Player,
                other => {
                    return Err(MeloError::Message(format!(
                        "unsupported_watch_event_kind:{other}"
                    )));
                }
            };
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }

    if kinds.is_empty() {
        return Err(MeloError::Message(
            "missing_watch_events: specify --events library,playlists[,player]".to_string(),
        ));
    }
    Ok(kinds)
}

/// 将 HTTP(S) base URL 转为 WS(S) base（无尾斜杠）。
///
/// # 参数
/// - `base_url`：如 `http://127.0.0.1:8787`
///
/// # 返回值
/// - `String`：如 `ws://127.0.0.1:8787`
pub fn http_base_to_ws_base(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if base.starts_with("ws://") || base.starts_with("wss://") {
        base.to_string()
    } else {
        format!("ws://{base}")
    }
}

/// 构造无凭证的订阅 URL。敏感令牌只随握手请求头发送。
pub fn build_ws_url(base_url: &str, kind: WatchEventKind) -> String {
    format!("{}{}", http_base_to_ws_base(base_url), kind.ws_path())
}

/// 包装一行 NDJSON 事件（stream 模式：不走 emit_success 数组 envelope）。
///
/// # 参数
/// - `stream`：stream 名
/// - `event`：事件 JSON
///
/// # 返回值
/// - `Value`：`{ ok, stream, event }`
pub fn wrap_ndjson_event(stream: &str, event: Value) -> Value {
    serde_json::json!({
        "ok": true,
        "stream": stream,
        "event": event,
    })
}

/// 运行 `melo watch`：多路 WS 并发读，stdout NDJSON，Ctrl+C 干净退出 0。
///
/// # 参数
/// - `events`：原始 kind 列表
/// - `max_events`：可选最大事件数（测/脚本短跑）；None 则直到信号
///
/// # 返回值
/// - `MeloResult<()>`：正常结束 Ok；连接/中断失败 Err
pub async fn run_watch(events: &[String], max_events: Option<u64>) -> MeloResult<()> {
    let kinds = parse_event_kinds(events)?;
    let base_url = match observe_read_only_daemon().await? {
        ObservedDaemon::Running { base_url, .. } => base_url,
        ObservedDaemon::Unavailable { reason, hint } => {
            return Err(print_unavailable_and_error(&reason, &hint));
        }
    };
    let token = crate::cli::client::api_token_from_env();
    run_watch_with_base(&base_url, &kinds, token.as_deref(), max_events).await
}

/// 在已知 base_url 上执行 watch（便于集成测试注入）。
///
/// # 参数
/// - `base_url`：HTTP base
/// - `kinds`：已解析 kind
/// - `token`：可选 token
/// - `max_events`：可选最大事件数
///
/// # 返回值
/// - `MeloResult<()>`：运行结果
pub async fn run_watch_with_base(
    base_url: &str,
    kinds: &[WatchEventKind],
    token: Option<&str>,
    max_events: Option<u64>,
) -> MeloResult<()> {
    let (tx, mut rx) = mpsc::channel::<MeloResult<(WatchEventKind, Value)>>(64);

    for kind in kinds.iter().copied() {
        let tx = tx.clone();
        let url = build_ws_url(base_url, kind);
        let token = token.map(str::to_owned);
        tokio::spawn(async move {
            if let Err(err) = pump_stream(url, token, kind, tx.clone()).await {
                let _ = tx.send(Err(err)).await;
            }
        });
    }
    drop(tx);

    let mut emitted = 0u64;
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                // 干净退出：SIGINT/SIGTERM 路径 exit 0
                return Ok(());
            }
            item = rx.recv() => {
                match item {
                    None => {
                        // 所有流结束
                        return Err(daemon_unavailable_error(
                            "watch stream closed",
                            "daemon disconnected; run `melo daemon start` and retry `melo watch`",
                        ));
                    }
                    Some(Err(err)) => {
                        return Err(map_watch_disconnect(err));
                    }
                    Some(Ok((kind, event))) => {
                        let line = wrap_ndjson_event(kind.as_str(), event);
                        write_ndjson_line(&line)?;
                        emitted = emitted.saturating_add(1);
                        if let Some(max) = max_events
                            && emitted >= max
                        {
                            return Ok(());
                        }
                    }
                }
            }
        }
    }
}

/// 单路 WS 泵：读 Text 帧并投递 JSON Value。
///
/// # 参数
/// - `url`：完整 WS URL
/// - `kind`：事件种类
/// - `tx`：事件通道
///
/// # 返回值
/// - `MeloResult<()>`：连接/读循环结果
async fn pump_stream(
    url: String,
    token: Option<String>,
    kind: WatchEventKind,
    tx: mpsc::Sender<MeloResult<(WatchEventKind, Value)>>,
) -> MeloResult<()> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let mut request = url
        .into_client_request()
        .map_err(|e| MeloError::Message(e.to_string()))?;
    if let Some(token) = token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let mut value = axum::http::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| MeloError::Message("invalid_authorization_header".into()))?;
        value.set_sensitive(true);
        request.headers_mut().insert("authorization", value);
    }
    let (stream, _response) = connect_async(request)
        .await
        .map_err(|err| MeloError::Message(format!("watch_connect_failed:{err}")))?;
    let mut stream = stream;

    while let Some(message) = stream.next().await {
        let message =
            message.map_err(|err| MeloError::Message(format!("watch_read_failed:{err}")))?;
        match message {
            Message::Text(text) => {
                let value: Value = serde_json::from_str(&text)
                    .map_err(|err| MeloError::Message(format!("watch_decode_failed:{err}")))?;
                if tx.send(Ok((kind, value))).await.is_err() {
                    break;
                }
            }
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) | Message::Binary(_) | Message::Frame(_) => {}
        }
    }
    Ok(())
}

/// 将连接/读失败映射为 daemon_unavailable（中途断开 exit 3）。
///
fn map_watch_disconnect(err: MeloError) -> MeloError {
    let raw = err.to_string();
    if raw.contains("daemon is unavailable") || raw.starts_with("daemon_unavailable") {
        return err;
    }
    let reason = format!("watch disconnected: {raw}");
    daemon_unavailable_error(
        &reason,
        "daemon disconnected; run `melo daemon start` and retry `melo watch`",
    )
}

/// 向 stdout 写一行 compact NDJSON 并 flush。
///
/// # 参数
/// - `value`：JSON 值
///
/// # 返回值
/// - `MeloResult<()>`：IO 结果
fn write_ndjson_line(value: &Value) -> MeloResult<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, value).map_err(|err| MeloError::Message(err.to_string()))?;
    writeln!(stdout).map_err(|err| MeloError::Message(err.to_string()))?;
    stdout
        .flush()
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

/// 测试辅助：短超时连接探测（不消费事件）。
///
/// # 参数
/// - `url`：WS URL
/// - `timeout`：超时
///
/// # 返回值
/// - `MeloResult<()>`：可连接则 Ok
#[cfg(test)]
pub async fn probe_connect(url: &str, timeout: std::time::Duration) -> MeloResult<()> {
    match tokio::time::timeout(timeout, connect_async(url)).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(err)) => Err(MeloError::Message(err.to_string())),
        Err(_) => Err(MeloError::Message("watch_connect_timeout".to_string())),
    }
}

#[cfg(test)]
mod tests;
