use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::player::audio_engine::output::list_output_devices;
use crate::domain::player::audio_engine::{
    AudioEngineStatus, AudioLevelSnapshot, AudioOutputDeviceInfo,
};

/// 音频输出设备列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AudioDevicesResponse {
    /// 系统可用音频输出设备清单。
    pub devices: Vec<AudioOutputDeviceInfo>,
}

/// 运行时切换音频引擎输出配置请求（独占/Bit-Perfect 与声卡选择）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct AudioConfigUpdateRequest {
    /// 可选：是否启用独占 / Bit-Perfect 输出模式。
    #[serde(default)]
    pub exclusive_mode: Option<bool>,
    /// 可选：目标输出设备名称或 ID（空字符串表示恢复系统默认设备）。
    #[serde(default)]
    pub output_device: Option<String>,
}

/// 枚举本机可用音频输出设备及其支持的采样率。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Result<Json<ApiResponse<AudioDevicesResponse>>, ApiError>`：设备列表响应
#[utoipa::path(
    get,
    path = "/api/audio/devices",
    operation_id = "audio_list_devices",
    responses(
        (status = 200, description = "可用音频输出设备列表", body = crate::api::response::ApiResponse<AudioDevicesResponse>)
    )
)]
pub async fn list_devices() -> Result<Json<ApiResponse<AudioDevicesResponse>>, ApiError> {
    let devices = list_output_devices();
    Ok(Json(ApiResponse::ok(AudioDevicesResponse { devices })))
}

/// 查询当前纯 Rust 音频引擎状态（采样率、位深、独占模式与当前输出设备）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<AudioEngineStatus>>, ApiError>`：音频引擎状态快照
#[utoipa::path(
    get,
    path = "/api/audio/status",
    operation_id = "audio_status",
    responses(
        (status = 200, description = "当前音频引擎状态", body = crate::api::response::ApiResponse<AudioEngineStatus>)
    )
)]
pub async fn status(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<AudioEngineStatus>>, ApiError> {
    let snapshot = match &state.audio_engine {
        Some(engine) => engine.status(),
        None => AudioEngineStatus {
            configured_device: state.settings.player.output_device.clone(),
            active_device: None,
            exclusive_mode: state.settings.player.exclusive_mode,
            exclusive_active: false,
            source_spec: None,
            output_sample_rate: None,
            output_channels: None,
            resampled: false,
        },
    };
    Ok(Json(ApiResponse::ok(snapshot)))
}

/// 运行时切换音频输出设备或独占/Bit-Perfect 模式（下一次切歌或重新加载时生效）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：待更新的独占开关与目标设备
///
/// # 返回值
/// - `Result<Json<ApiResponse<AudioEngineStatus>>, ApiError>`：更新后的引擎状态快照
#[utoipa::path(
    post,
    path = "/api/audio/config",
    request_body = AudioConfigUpdateRequest,
    responses(
        (status = 200, description = "更新后的音频引擎状态", body = crate::api::response::ApiResponse<AudioEngineStatus>)
    )
)]
pub async fn update_config(
    State(state): State<AppState>,
    Json(req): Json<AudioConfigUpdateRequest>,
) -> Result<Json<ApiResponse<AudioEngineStatus>>, ApiError> {
    let Some(engine) = &state.audio_engine else {
        return Err(ApiError::invalid_request(
            "audio_engine_unavailable_in_current_backend",
        ));
    };

    if let Some(exclusive) = req.exclusive_mode {
        engine.set_exclusive_mode(exclusive);
    }
    if let Some(device) = req.output_device {
        let normalized = device.trim();
        engine.set_output_device(if normalized.is_empty() {
            None
        } else {
            Some(normalized.to_string())
        });
    }

    Ok(Json(ApiResponse::ok(engine.status())))
}

/// 读取当前非阻塞实时电平/频谱快照（供播放页动效按需拉取）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<AudioLevelSnapshot>>, ApiError>`：最新电平与 16 频段能量快照
#[utoipa::path(
    get,
    path = "/api/audio/meter",
    responses(
        (status = 200, description = "当前实时电平与频谱快照", body = crate::api::response::ApiResponse<AudioLevelSnapshot>)
    )
)]
pub async fn meter(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<AudioLevelSnapshot>>, ApiError> {
    let snapshot = state
        .audio_engine
        .as_ref()
        .map(|engine| engine.level_snapshot())
        .unwrap_or_default();
    Ok(Json(ApiResponse::ok(snapshot)))
}
