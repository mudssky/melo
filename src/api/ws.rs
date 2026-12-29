use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;

use crate::daemon::app::AppState;
use crate::daemon::auth::upgrade_websocket;
use crate::domain::events::{LibraryEvent, PlaylistEvent};

/// WebSocket 鉴权 query 参数（浏览器难设自定义头时使用）。
#[derive(Debug, Default, Deserialize)]
pub struct WsAuthQuery {
    /// 与 HTTP Bearer 相同的静态 token。
    pub token: Option<String>,
}

/// 升级为播放器快照 WebSocket 连接。
///
/// # 参数
/// - `socket`：WebSocket 升级请求
/// - `state`：应用状态
///
/// # 返回值
/// - `Response`：升级响应
#[utoipa::path(
    get,
    path = "/api/ws/player",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    responses(
        (status = 101, description = "升级为播放器快照 WebSocket 流")
    )
)]
pub async fn player_updates(
    Query(query): Query<WsAuthQuery>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    upgrade_websocket(
        socket,
        state,
        &headers,
        query.token.as_deref(),
        stream_player_snapshots,
    )
}

/// 升级为 TUI 聚合快照 WebSocket 连接。
///
/// # 参数
/// - `socket`：WebSocket 升级请求
/// - `state`：应用状态
///
/// # 返回值
/// - `Response`：升级响应
#[utoipa::path(
    get,
    path = "/api/ws/tui",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    responses(
        (status = 101, description = "升级为 TUI 聚合状态 WebSocket 流")
    )
)]
pub async fn tui_updates(
    Query(query): Query<WsAuthQuery>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    upgrade_websocket(
        socket,
        state,
        &headers,
        query.token.as_deref(),
        stream_tui_snapshots,
    )
}

/// 升级为轻量播放运行时 WebSocket 连接。
///
/// # 参数
/// - `socket`：WebSocket 升级请求
/// - `state`：应用状态
///
/// # 返回值
/// - `Response`：升级响应
/// 升级为远端播放运行时 WebSocket 连接。
///
/// # 参数
/// - `socket`：升级请求
/// - `State(state)`：应用状态
/// - `headers`：升级请求头
/// - `Query(query)`：可选 token
///
/// # 返回值
/// - `Response`：升级响应
#[utoipa::path(
    get,
    path = "/api/ws/playback/runtime",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    responses(
        (status = 101, description = "升级为播放运行时快照 WebSocket 流")
    )
)]
pub async fn playback_runtime_updates(
    Query(query): Query<WsAuthQuery>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    upgrade_websocket(
        socket,
        state,
        &headers,
        query.token.as_deref(),
        stream_playback_runtime,
    )
}

/// 升级为实时音频电平/频谱 WebSocket 连接（按需订阅，20Hz 轻量节流推送，零侵入播放路径）。
///
/// # 参数
/// - `query`：可选 token 查询参数
/// - `headers`：升级请求头
/// - `socket`：WebSocket 升级请求
/// - `state`：应用状态
///
/// # 返回值
/// - `Response`：升级响应
#[utoipa::path(
    get,
    path = "/api/ws/audio/meter",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    responses(
        (status = 101, description = "升级为实时音频电平/频谱 WebSocket 流")
    )
)]
pub async fn audio_meter_updates(
    Query(query): Query<WsAuthQuery>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    upgrade_websocket(
        socket,
        state,
        &headers,
        query.token.as_deref(),
        stream_audio_meter,
    )
}

/// 升级为媒体库变更 WebSocket 连接。
///
/// # 参数
/// - `socket`：WebSocket 升级请求
/// - `state`：应用状态
///
/// # 返回值
/// - `Response`：升级响应
#[utoipa::path(
    get,
    path = "/api/ws/library",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    responses(
        (status = 101, description = "升级为媒体库变更事件 WebSocket 流")
    )
)]
pub async fn library_updates(
    Query(query): Query<WsAuthQuery>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    upgrade_websocket(
        socket,
        state,
        &headers,
        query.token.as_deref(),
        stream_library_events,
    )
}

/// 升级为歌单变更 WebSocket 连接。
///
/// # 参数
/// - `socket`：WebSocket 升级请求
/// - `state`：应用状态
///
/// # 返回值
/// - `Response`：升级响应
#[utoipa::path(
    get,
    path = "/api/ws/playlists",
    security(("bearerAuth"=[]),("sessionCookie"=[]),("mediaTicket"=[])),
    responses(
        (status = 101, description = "升级为歌单变更事件 WebSocket 流")
    )
)]
pub async fn playlist_updates(
    Query(query): Query<WsAuthQuery>,
    headers: HeaderMap,
    socket: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    upgrade_websocket(
        socket,
        state,
        &headers,
        query.token.as_deref(),
        stream_playlist_events,
    )
}

/// 推送流空闲时也要消费关闭帧，并在停机时释放 socket 和 AppState。
async fn until_closed<T>(
    socket: &mut WebSocket,
    state: &AppState,
    event: impl Future<Output = T>,
) -> Option<T> {
    tokio::pin!(event);
    loop {
        tokio::select! {
            _=state.wait_for_shutdown()=>return None,
            msg=socket.recv()=>match msg {
                Some(Ok(Message::Close(_)))|Some(Err(_))|None=>return None,
                _=>continue,
            },
            result=&mut event=>return Some(result),
        }
    }
}

/// 持续向客户端发送播放器快照。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `state`：应用状态
///
/// # 返回值
/// - 无
async fn stream_player_snapshots(mut socket: WebSocket, state: AppState) {
    let mut receiver = state.player.subscribe();
    let initial_snapshot = receiver.borrow().clone();
    if send_payload(&mut socket, &initial_snapshot).await.is_err() {
        return;
    }

    while let Some(Ok(())) = until_closed(&mut socket, &state, receiver.changed()).await {
        let snapshot = receiver.borrow().clone();
        if send_payload(&mut socket, &snapshot).await.is_err() {
            break;
        }
    }
}

/// 持续向客户端发送 TUI 聚合快照。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `state`：应用状态
///
/// # 返回值
/// - 无
async fn stream_tui_snapshots(mut socket: WebSocket, state: AppState) {
    let mut player_rx = state.player.subscribe();
    let mut task_rx = state.runtime_tasks().subscribe();

    let mut library = state.events.subscribe_library();
    let mut playlists = state.events.subscribe_playlist();
    let Ok(mut snapshot) = state.tui_snapshot().await else {
        return;
    };
    loop {
        if send_payload(&mut socket, &snapshot).await.is_err() {
            break;
        }
        // 进度 tick 不应反复查询歌曲、歌词和所有智能歌单。内容变化才重建聚合。
        let event = async {
            tokio::select! {
                changed=player_rx.changed()=>changed.ok().map(|_|false),
                changed=task_rx.changed()=>changed.ok().map(|_|true),
                _=library.recv()=>Some(true),
                _=playlists.recv()=>Some(true),
            }
        };
        let Some(Some(rebuild)) = until_closed(&mut socket, &state, event).await else {
            break;
        };
        let player = player_rx.borrow_and_update().clone();
        if !rebuild
            && player.current_song == snapshot.player.current_song
            && player.queue_preview == snapshot.player.queue_preview
        {
            snapshot.player = player;
        } else if let Ok(next) = state.tui_snapshot().await {
            snapshot = next;
        } else {
            break;
        }
    }
}

/// 持续向客户端发送轻量播放运行时快照。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `state`：应用状态
///
/// # 返回值
/// - 无
async fn stream_playback_runtime(mut socket: WebSocket, state: AppState) {
    let mut receiver = state.player.subscribe();
    let initial_snapshot = state.playback_runtime_snapshot().await;
    if send_payload(&mut socket, &initial_snapshot).await.is_err() {
        return;
    }

    while let Some(Ok(())) = until_closed(&mut socket, &state, receiver.changed()).await {
        let snapshot = state.playback_runtime_snapshot().await;
        if send_payload(&mut socket, &snapshot).await.is_err() {
            break;
        }
    }
}

/// 按 20Hz 节流持续向订阅端发送音频电平与 16 频段频谱快照。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `state`：应用状态
///
/// # 返回值
/// - 无
async fn stream_audio_meter(mut socket: WebSocket, state: AppState) {
    let mut ticker = tokio::time::interval(std::time::Duration::from_millis(50));
    loop {
        if until_closed(&mut socket, &state, ticker.tick())
            .await
            .is_none()
        {
            break;
        }
        let snapshot = state
            .audio_engine
            .as_ref()
            .map(|engine| engine.level_snapshot())
            .unwrap_or_default();
        if send_payload(&mut socket, &snapshot).await.is_err() {
            break;
        }
    }
}

/// 持续向客户端推送媒体库变更事件。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `state`：应用状态
///
/// # 返回值
/// - 无
async fn stream_library_events(mut socket: WebSocket, state: AppState) {
    let mut receiver = state.events.subscribe_library();
    loop {
        let Some(result) = until_closed(&mut socket, &state, receiver.recv()).await else {
            break;
        };
        match result {
            Ok(event) => {
                if send_library_event(&mut socket, &event).await.is_err() {
                    break;
                }
            }
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => break,
        }
    }
}

/// 持续向客户端推送歌单变更事件。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `state`：应用状态
///
/// # 返回值
/// - 无
async fn stream_playlist_events(mut socket: WebSocket, state: AppState) {
    let mut receiver = state.events.subscribe_playlist();
    loop {
        let Some(result) = until_closed(&mut socket, &state, receiver.recv()).await else {
            break;
        };
        match result {
            Ok(event) => {
                if send_playlist_event(&mut socket, &event).await.is_err() {
                    break;
                }
            }
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => break,
        }
    }
}

/// 发送媒体库事件 JSON。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `event`：媒体库事件
///
/// # 返回值
/// - `Result<(), axum::Error>`：发送结果
async fn send_library_event(
    socket: &mut WebSocket,
    event: &LibraryEvent,
) -> Result<(), axum::Error> {
    send_payload(socket, event).await
}

/// 发送歌单事件 JSON。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `event`：歌单事件
///
/// # 返回值
/// - `Result<(), axum::Error>`：发送结果
async fn send_playlist_event(
    socket: &mut WebSocket,
    event: &PlaylistEvent,
) -> Result<(), axum::Error> {
    send_payload(socket, event).await
}

/// 序列化并发送单条 JSON 负载。
///
/// # 参数
/// - `socket`：WebSocket 连接
/// - `payload`：待发送负载
///
/// # 返回值
/// - `Result<(), axum::Error>`：发送结果
async fn send_payload<T>(socket: &mut WebSocket, payload: &T) -> Result<(), axum::Error>
where
    T: Serialize,
{
    let payload = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    tokio::time::timeout(
        std::time::Duration::from_secs(10),
        socket.send(Message::Text(payload.into())),
    )
    .await
    .map_err(axum::Error::new)?
}
