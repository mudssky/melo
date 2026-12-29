use axum::http::HeaderMap;
use axum::{Json, extract::State};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::playback_scope::{PlaybackScope, resolve_playback_scope};
use crate::api::response::ApiResponse;
use crate::core::model::player::RepeatMode;
use crate::daemon::app::AppState;

/// 调整播放器音量的请求体。
#[derive(Debug, serde::Deserialize, ToSchema)]
pub struct PlayerVolumeRequest {
    /// 目标音量百分比。
    pub volume_percent: u8,
}

/// 调整播放器模式的请求体。
#[derive(Debug, serde::Deserialize, ToSchema)]
pub struct PlayerModeRequest {
    /// 目标循环模式。
    pub repeat_mode: Option<String>,
    /// 是否启用随机播放。
    pub shuffle_enabled: Option<bool>,
}

/// 调整播放位置的请求体。
#[derive(Debug, serde::Deserialize, ToSchema)]
pub struct SeekRequest {
    /// 目标位置：纯数字表示绝对秒，`+N`/`-N` 表示相对偏移，支持 `s`/`m` 后缀。
    pub target: String,
}

/// 返回当前播放器状态快照。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回
/// - `Json<ApiResponse<PlayerSnapshot>>`：播放器快照
#[utoipa::path(
    get,
    path = "/api/player/status",
    operation_id = "player_status",
    responses(
        (status = 200, description = "当前播放器状态", body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>)
    )
)]
pub async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => Ok(Json(ApiResponse::ok(state.player.snapshot().await))),
        PlaybackScope::Client(client_id) => state
            .client_sessions
            .snapshot(&client_id)
            .map(ApiResponse::ok)
            .map(Json)
            .map_err(ApiError::from),
    }
}

/// 请求 daemon 开始播放。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlayerSnapshot>>, ApiError>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/play", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn play(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .play()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 暂停播放。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/pause", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn pause(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .pause()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 切换播放状态。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/toggle", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn toggle(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .toggle()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 停止播放。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/stop", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn stop(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .stop()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 切到下一首。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/next", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn next(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .next()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 切到上一首。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/prev", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn prev(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .prev()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 切到下一首但不启动后端出声（浏览器播放模式）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新快照
#[utoipa::path(post, path = "/api/player/skip-next", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn skip_next(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => state
            .player
            .skip_next()
            .await
            .map(ApiResponse::ok)
            .map(Json)
            .map_err(ApiError::from),
        PlaybackScope::Client(client_id) => state
            .client_sessions
            .skip_next(&client_id)
            .map(ApiResponse::ok)
            .map(Json)
            .map_err(ApiError::from),
    }
}

/// 切到上一首但不启动后端出声（浏览器播放模式）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新快照
#[utoipa::path(post, path = "/api/player/skip-prev", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 409, body = crate::api::response::ApiResponse<serde_json::Value>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn skip_prev(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => state
            .player
            .skip_prev()
            .await
            .map(ApiResponse::ok)
            .map(Json)
            .map_err(ApiError::from),
        PlaybackScope::Client(client_id) => state
            .client_sessions
            .skip_prev(&client_id)
            .map(ApiResponse::ok)
            .map(Json)
            .map_err(ApiError::from),
    }
}

/// 请求 daemon 调整音量。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：音量调整请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/player/volume",
    request_body = PlayerVolumeRequest,
    responses(
        (status = 200, description = "更新音量后的快照", body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>),
        (status = 400, description = "音量参数无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, description = "更新音量失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn set_volume(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PlayerVolumeRequest>,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .set_volume_percent(request.volume_percent)
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 进入静音状态。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/mute", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn mute(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .mute()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 取消静音。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(post, path = "/api/player/unmute", responses((status = 200, body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>), (status = 500, body = crate::api::response::ApiResponse<serde_json::Value>)))]
pub async fn unmute(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .unmute()
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(ApiError::from)
}

/// 请求 daemon 更新循环/随机模式。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：模式调整请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：最新播放器快照
#[utoipa::path(
    post,
    path = "/api/player/mode",
    request_body = PlayerModeRequest,
    responses(
        (status = 200, description = "更新模式后的快照", body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>),
        (status = 400, description = "模式参数无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, description = "更新模式失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn set_mode(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<PlayerModeRequest>,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    match resolve_playback_scope(&headers)? {
        PlaybackScope::Server => {
            let mut snapshot = state.player.snapshot().await;
            if let Some(repeat_mode) = request.repeat_mode {
                snapshot = state
                    .player
                    .set_repeat_mode(parse_repeat_mode(&repeat_mode))
                    .await
                    .map_err(ApiError::from)?;
            }
            if let Some(shuffle_enabled) = request.shuffle_enabled {
                snapshot = state
                    .player
                    .set_shuffle_enabled(shuffle_enabled)
                    .await
                    .map_err(ApiError::from)?;
            }
            Ok(Json(ApiResponse::ok(snapshot)))
        }
        PlaybackScope::Client(client_id) => {
            let mut snapshot = state
                .client_sessions
                .snapshot(&client_id)
                .map_err(ApiError::from)?;
            if let Some(repeat_mode) = request.repeat_mode {
                snapshot = state
                    .client_sessions
                    .set_repeat_mode(&client_id, parse_repeat_mode(&repeat_mode))
                    .map_err(ApiError::from)?;
            }
            if let Some(shuffle_enabled) = request.shuffle_enabled {
                snapshot = state
                    .client_sessions
                    .set_shuffle_enabled(&client_id, shuffle_enabled)
                    .map_err(ApiError::from)?;
            }
            Ok(Json(ApiResponse::ok(snapshot)))
        }
    }
}

/// 请求 daemon 跳转到指定播放位置。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：seek 请求
///
/// # 返回值
/// - `Json<PlayerSnapshot>`：更新后的最新快照
#[utoipa::path(
    post,
    path = "/api/player/seek",
    request_body = SeekRequest,
    responses(
        (status = 200, description = "跳转后的播放器快照", body = crate::api::response::ApiResponse<crate::core::model::player::PlayerSnapshot>),
        (status = 400, description = "目标位置无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 409, description = "当前无可跳转曲目", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, description = "跳转失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn seek(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<SeekRequest>,
) -> Result<Json<ApiResponse<crate::core::model::player::PlayerSnapshot>>, ApiError> {
    ensure_server_output_control(&state, &headers)?;
    state
        .player
        .seek_with(|current| parse_seek_target(&request.target, current))
        .await
        .map(ApiResponse::ok)
        .map(Json)
        .map_err(|err| {
            let msg = err.to_string();
            if msg == "cannot seek when no track is current" {
                ApiError {
                    status: axum::http::StatusCode::CONFLICT,
                    code: 1201,
                    msg,
                    data: None,
                }
            } else if msg.starts_with("invalid seek target")
                || msg == "seek target must not be empty"
            {
                ApiError::invalid_request(msg)
            } else {
                ApiError::from(err)
            }
        })
}

/// client 域拒绝服务器出声；server 域且带 client_id 时校验出声锁。
///
/// # 参数
/// - `state`：应用状态
/// - `headers`：请求头
///
/// # 返回值
/// - `Result<(), ApiError>`
fn ensure_server_output_control(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    match resolve_playback_scope(headers)? {
        PlaybackScope::Client(_) => Err(ApiError::client_scope_no_server_output()),
        PlaybackScope::Server => {
            let client_id = crate::api::playback_scope::optional_client_id(headers)?;
            state
                .output_lock
                .ensure_controller(
                    client_id.as_deref(),
                    std::time::Instant::now(),
                    state.settings.player.output_lock_ttl_secs,
                )
                .map_err(ApiError::from)?;
            Ok(())
        }
    }
}

/// 解析对外传入的循环模式字符串。
///
/// # 参数
/// - `value`：对外传入的模式字符串
///
/// # 返回值
/// - `RepeatMode`：解析后的循环模式
fn parse_repeat_mode(value: &str) -> RepeatMode {
    match value {
        "one" => RepeatMode::One,
        "all" => RepeatMode::All,
        _ => RepeatMode::Off,
    }
}

/// 解析 seek 目标字符串为绝对秒数。
///
/// # 参数
/// - `target`：`"30"` / `"+5s"` / `"-10s"` / `"+1m"` 等目标文本
/// - `current`：当前播放位置秒数（相对偏移时使用）
///
/// # 返回值
/// - `MeloResult<f64>`：解析后的绝对秒数
pub fn parse_seek_target(target: &str, current: f64) -> crate::core::error::MeloResult<f64> {
    use crate::core::error::MeloError;

    let raw = target.trim();
    if raw.is_empty() {
        return Err(MeloError::Message(
            "seek target must not be empty".to_string(),
        ));
    }

    let (relative, body) = if let Some(rest) = raw.strip_prefix('+') {
        (Some(1.0_f64), rest)
    } else if let Some(rest) = raw.strip_prefix('-') {
        (Some(-1.0_f64), rest)
    } else {
        (None, raw)
    };

    let (number_text, unit_scale) =
        if let Some(rest) = body.strip_suffix('m').or_else(|| body.strip_suffix('M')) {
            (rest, 60.0_f64)
        } else if let Some(rest) = body.strip_suffix('s').or_else(|| body.strip_suffix('S')) {
            (rest, 1.0_f64)
        } else {
            (body, 1.0_f64)
        };

    let magnitude: f64 = number_text
        .trim()
        .parse()
        .map_err(|_| MeloError::Message(format!("invalid seek target: {target}")))?;
    if !magnitude.is_finite() || magnitude < 0.0 {
        return Err(MeloError::Message(format!("invalid seek target: {target}")));
    }

    let delta = magnitude * unit_scale;
    let absolute = match relative {
        Some(sign) => current + sign * delta,
        None => delta,
    };
    Ok(absolute.max(0.0))
}
