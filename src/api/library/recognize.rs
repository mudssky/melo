use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::audio_capture::{
    CaptureDevicesResponse, LiveRecognizeSnapshot, LiveRecognizeStartOptions, list_capture_devices,
};
use crate::domain::library::landmark::{
    LandmarkCoverageSummary, LandmarkIndexOptions, LandmarkJobSnapshot, RecognizeAudioResponse,
    get_landmark_coverage,
};

/// 上传音频片段识曲允许的最大文件字节数（25 MiB）。
pub const MAX_RECOGNIZE_AUDIO_BYTES: usize = 25 * 1024 * 1024;

/// 离线听歌识曲索引覆盖率与后台构建状态响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecognizeStatusResponse {
    /// 曲库 Landmark 星座图索引覆盖率统计摘要（仅存本地 SQLite，不改音频原文件）。
    pub coverage: LandmarkCoverageSummary,
    /// 当前是否有后台 Landmark 索引构建任务正在运行。
    pub running: bool,
    /// 当前或最近一次后台构建任务进度快照。
    pub job: Option<LandmarkJobSnapshot>,
}

/// 取消后台 Landmark 索引构建响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RecognizeCancelResponse {
    /// 是否成功发送取消信号。
    pub cancelled: bool,
}

/// 音频片段上传识曲查询参数。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct RecognizeAudioQuery {
    /// 可选原始文件名（用于辅助推断音频容器扩展名，如 `clip.wav` / `snippet.mp3`）。
    pub filename: Option<String>,
    /// 最多返回的曲库命中候选数（默认 5，范围 1..=20）。
    pub top_k: Option<usize>,
}

/// 停止本机实时听歌识曲会话响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LiveRecognizeStopResponse {
    /// 是否存在并停止了活跃监听会话。
    pub stopped: bool,
}

/// 查询本地离线听歌识曲 Landmark 索引覆盖率与后台构建进度。
///
/// # 参数
/// - `state`：应用共享状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<RecognizeStatusResponse>>, ApiError>`：覆盖率与任务快照
#[utoipa::path(
    get,
    path = "/api/library/recognize/status",
    responses(
        (status = 200, description = "离线听歌识曲索引覆盖率与任务状态", body = crate::api::response::ApiResponse<RecognizeStatusResponse>),
        (status = 500, description = "查询失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn recognize_status(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<RecognizeStatusResponse>>, ApiError> {
    let coverage = get_landmark_coverage(&state.settings)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(RecognizeStatusResponse {
        coverage,
        running: state.landmark_manager.is_running(),
        job: state.landmark_manager.snapshot(),
    })))
}

/// 启动后台低优先级 Landmark 星座图索引构建任务（只读打开原文件，仅写本地 SQLite）。
///
/// # 参数
/// - `state`：应用共享状态
/// - `payload`：可选过滤与强制重算参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LandmarkJobSnapshot>>, ApiError>`：任务快照
#[utoipa::path(
    post,
    path = "/api/library/recognize/index",
    request_body = Option<LandmarkIndexOptions>,
    responses(
        (status = 200, description = "已启动或正在运行的后台 Landmark 索引构建任务", body = crate::api::response::ApiResponse<LandmarkJobSnapshot>)
    )
)]
pub async fn start_landmark_index(
    State(state): State<AppState>,
    payload: Option<Json<LandmarkIndexOptions>>,
) -> Result<Json<ApiResponse<LandmarkJobSnapshot>>, ApiError> {
    let options = payload.map(|Json(v)| v).unwrap_or_default();
    let snapshot = state
        .landmark_manager
        .start_background_index(state.settings.clone(), options);
    Ok(Json(ApiResponse::ok(snapshot)))
}

/// 请求取消正在进行的后台 Landmark 索引构建任务。
///
/// # 参数
/// - `state`：应用共享状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<RecognizeCancelResponse>>, ApiError>`：取消结果
#[utoipa::path(
    post,
    path = "/api/library/recognize/index/cancel",
    responses(
        (status = 200, description = "取消结果", body = crate::api::response::ApiResponse<RecognizeCancelResponse>)
    )
)]
pub async fn cancel_landmark_index(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<RecognizeCancelResponse>>, ApiError> {
    Ok(Json(ApiResponse::ok(RecognizeCancelResponse {
        cancelled: state.landmark_manager.cancel(),
    })))
}

/// 上传一段原始音频字节（WAV / MP3 / FLAC / M4A / OGG / AAC），在本地曲库内执行纯离线 Landmark 声学识曲。
///
/// # 参数
/// - `state`：应用共享状态
/// - `query`：可选文件名提示与返回条数上限
/// - `body`：原始音频二进制字节流（最大 25 MiB）
///
/// # 返回值
/// - `Result<Json<ApiResponse<RecognizeAudioResponse>>, ApiError>`：曲库命中候选与精确时间偏移
#[utoipa::path(
    post,
    path = "/api/library/recognize/audio",
    params(RecognizeAudioQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "原始音频片段字节流（WAV/MP3/FLAC/M4A/OGG/AAC）"),
    responses(
        (status = 200, description = "本地曲库离线识曲结果", body = crate::api::response::ApiResponse<RecognizeAudioResponse>),
        (status = 400, description = "音频无效或超出体积上限", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn recognize_audio_upload(
    State(state): State<AppState>,
    Query(query): Query<RecognizeAudioQuery>,
    body: Bytes,
) -> Result<Json<ApiResponse<RecognizeAudioResponse>>, ApiError> {
    if body.is_empty() {
        return Err(ApiError::invalid_request("audio_payload_empty"));
    }
    if body.len() > MAX_RECOGNIZE_AUDIO_BYTES {
        return Err(ApiError::invalid_request("audio_payload_too_large"));
    }
    let ext_hint = query.filename.as_deref().and_then(|name| {
        std::path::Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
    });
    let top_k = query.top_k.unwrap_or(5).clamp(1, 20);
    let result = state
        .landmark_manager
        .recognize_audio_bytes(&state.settings, body.to_vec(), ext_hint, top_k)
        .await
        .map_err(|err| ApiError::invalid_request(err.to_string()))?;
    Ok(Json(ApiResponse::ok(result)))
}

/// 枚举本机 daemon 可用于实时听歌识曲的麦克风与系统音频环回（Loopback）设备。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Result<Json<ApiResponse<CaptureDevicesResponse>>, ApiError>`：设备列表与分平台说明
#[utoipa::path(
    get,
    path = "/api/library/recognize/devices",
    responses(
        (status = 200, description = "本机可用音频采集与环回设备列表", body = crate::api::response::ApiResponse<CaptureDevicesResponse>)
    )
)]
pub async fn list_recognize_devices() -> Result<Json<ApiResponse<CaptureDevicesResponse>>, ApiError>
{
    let devices = tokio::task::spawn_blocking(list_capture_devices)
        .await
        .map_err(|err| ApiError::internal(format!("list_capture_devices_failed: {err}")))?;
    Ok(Json(ApiResponse::ok(devices)))
}

/// 启动本机 daemon 实时听歌识曲会话（支持系统音频 Loopback / 麦克风与 4s/8s/12s 渐进早停）。
///
/// # 参数
/// - `state`：应用共享状态
/// - `payload`：可选设备选择与最大监听时长配置
///
/// # 返回值
/// - `Result<Json<ApiResponse<LiveRecognizeSnapshot>>, ApiError>`：监听会话初始快照
#[utoipa::path(
    post,
    path = "/api/library/recognize/live/start",
    request_body = Option<LiveRecognizeStartOptions>,
    responses(
        (status = 200, description = "已启动本机实时听歌识曲会话", body = crate::api::response::ApiResponse<LiveRecognizeSnapshot>),
        (status = 400, description = "无可用采集设备或参数无效", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn start_live_recognize(
    State(state): State<AppState>,
    payload: Option<Json<LiveRecognizeStartOptions>>,
) -> Result<Json<ApiResponse<LiveRecognizeSnapshot>>, ApiError> {
    let options = payload.map(|Json(v)| v).unwrap_or_default();
    let snapshot = state
        .live_recognize_manager
        .start(
            state.settings.clone(),
            state.landmark_manager.clone(),
            options,
        )
        .map_err(|err| ApiError::invalid_request(err.to_string()))?;
    Ok(Json(ApiResponse::ok(snapshot)))
}

/// 查询当前本机实时听歌识曲会话进度、输入电平与命中候选结果。
///
/// # 参数
/// - `state`：应用共享状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<LiveRecognizeSnapshot>>, ApiError>`：会话实时快照
#[utoipa::path(
    get,
    path = "/api/library/recognize/live/status",
    responses(
        (status = 200, description = "本机实时听歌识曲会话快照", body = crate::api::response::ApiResponse<LiveRecognizeSnapshot>)
    )
)]
pub async fn live_recognize_status(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<LiveRecognizeSnapshot>>, ApiError> {
    Ok(Json(ApiResponse::ok(
        state.live_recognize_manager.snapshot(),
    )))
}

/// 停止当前正在运行的本机实时听歌识曲会话并立即释放声卡。
///
/// # 参数
/// - `state`：应用共享状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<LiveRecognizeStopResponse>>, ApiError>`：停止结果
#[utoipa::path(
    post,
    path = "/api/library/recognize/live/stop",
    responses(
        (status = 200, description = "停止本机实时听歌识曲会话结果", body = crate::api::response::ApiResponse<LiveRecognizeStopResponse>)
    )
)]
pub async fn stop_live_recognize(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<LiveRecognizeStopResponse>>, ApiError> {
    Ok(Json(ApiResponse::ok(LiveRecognizeStopResponse {
        stopped: state.live_recognize_manager.stop(),
    })))
}
