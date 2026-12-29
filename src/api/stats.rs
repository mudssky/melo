use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::stats::{
    BatchRecordPlayEventsRequest, BatchRecordPlayEventsResponse, ClientDeviceItem,
    ContextStatsResponse, ListeningOverviewResponse, PlayEventItem, RecordPlayEventInput,
    SongStatsResponse, StatsTimeRange, UpsertDeviceInput,
};

/// 单曲统计查询参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct SongStatsQuery {
    /// 返回的播放记录明细条数上限（默认 `50`，最大 `200`）。
    pub limit: Option<usize>,
}

/// 全局统计总览查询参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct OverviewStatsQuery {
    /// 时间窗口（`7d` / `30d` / `year` / `all`，默认 `all`）。
    pub range: Option<String>,
    /// 最近播放明细条数上限（默认 `30`，最大 `100`）。
    pub recent_limit: Option<usize>,
}

/// 歌单/文件夹/专辑上下文统计请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct ContextStatsRequest {
    /// 来源类型（`playlist` / `folder` / `album`）。
    pub context_kind: String,
    /// 来源稳定键（如 `playlist:夏日精选` / `folder:1:Anime` / `album:42`）。
    pub context_key: String,
    /// 该歌单/专辑包含的歌曲 ID 列表。
    #[serde(default)]
    pub song_ids: Vec<i64>,
}

/// 设备注册/改名请求体（路径提供 `device_id`）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct UpdateDeviceRequest {
    /// 自定义设备昵称；传空字符串表示清空昵称、恢复自动识别名。
    pub nickname: Option<String>,
    /// 自动识别的默认名称（如 `Edge · Windows`）。
    pub default_name: Option<String>,
    /// 客户端类型（`web` / `tauri` / `tui` / `daemon`）。
    pub client_kind: Option<String>,
    /// 操作系统/平台。
    pub platform: Option<String>,
    /// User-Agent。
    pub user_agent: Option<String>,
}

/// 删除设备响应。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct DeleteDeviceResponse {
    /// 被删除的设备 ID。
    pub device_id: String,
    /// 是否实际删除了记录。
    pub deleted: bool,
}

/// 上报一次听歌播放事件。
///
/// # 参数
/// - `state`：应用状态
/// - `payload`：单次播放事件详情
///
/// # 返回值
/// - `Result<Json<ApiResponse<PlayEventItem>>, ApiError>`：落库后的播放事件记录
#[utoipa::path(
    post,
    path = "/api/stats/play-events",
    operation_id = "stats_record_play_event",
    request_body = RecordPlayEventInput,
    responses(
        (status = 200, description = "上报成功", body = ApiResponse<PlayEventItem>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn record_play_event(
    State(state): State<AppState>,
    Json(payload): Json<RecordPlayEventInput>,
) -> Result<Json<ApiResponse<PlayEventItem>>, ApiError> {
    let item = state
        .stats
        .record_play_event(payload)
        .await
        .map_err(|err| ApiError::invalid_request(err.to_string()))?;
    Ok(Json(ApiResponse::ok(item)))
}

/// 批量幂等补报桌面端离线播放事件（按 `client_event_id` 去重，支持 `audio_hash` 兜底匹配曲目）。
///
/// # 参数
/// - `state`：应用状态
/// - `payload`：离线播放事件批次
///
/// # 返回值
/// - `Result<Json<ApiResponse<BatchRecordPlayEventsResponse>>, ApiError>`：批量入库结果与已确认事件 ID
#[utoipa::path(
    post,
    path = "/api/stats/play-events/batch",
    operation_id = "stats_record_play_events_batch",
    request_body = BatchRecordPlayEventsRequest,
    responses(
        (status = 200, description = "批量补报完成", body = ApiResponse<BatchRecordPlayEventsResponse>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn record_play_events_batch(
    State(state): State<AppState>,
    Json(payload): Json<BatchRecordPlayEventsRequest>,
) -> Result<Json<ApiResponse<BatchRecordPlayEventsResponse>>, ApiError> {
    let data = state
        .stats
        .record_play_events_batch(payload)
        .await
        .map_err(|err| ApiError::invalid_request(err.to_string()))?;
    Ok(Json(ApiResponse::ok(data)))
}

/// 查询全局听歌画像、排行榜、设备分布与最近播放流水。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：时间窗与明细上限
///
/// # 返回值
/// - `Result<Json<ApiResponse<ListeningOverviewResponse>>, ApiError>`：全局统计总览
#[utoipa::path(
    get,
    path = "/api/stats/overview",
    operation_id = "stats_overview",
    params(OverviewStatsQuery),
    responses(
        (status = 200, description = "全局听歌统计总览", body = ApiResponse<ListeningOverviewResponse>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn overview(
    State(state): State<AppState>,
    Query(query): Query<OverviewStatsQuery>,
) -> Result<Json<ApiResponse<ListeningOverviewResponse>>, ApiError> {
    let range = StatsTimeRange::from_str_lossy(query.range.as_deref());
    let limit = query.recent_limit.unwrap_or(30);
    let data = state
        .stats
        .get_overview_stats(range, limit)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok(Json(ApiResponse::ok(data)))
}

/// 查询单曲听歌足迹与完整播放记录时间轴。
///
/// # 参数
/// - `state`：应用状态
/// - `id`：歌曲 ID
/// - `query`：明细条数限制
///
/// # 返回值
/// - `Result<Json<ApiResponse<SongStatsResponse>>, ApiError>`：单曲足迹数据
#[utoipa::path(
    get,
    path = "/api/stats/songs/{id}",
    operation_id = "stats_song_detail",
    params(
        ("id" = i64, Path, description = "歌曲 ID"),
        SongStatsQuery
    ),
    responses(
        (status = 200, description = "单曲听歌足迹", body = ApiResponse<SongStatsResponse>),
        (status = 404, description = "歌曲不存在")
    ),
    security(("bearerAuth" = []))
)]
pub async fn song_stats(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<SongStatsQuery>,
) -> Result<Json<ApiResponse<SongStatsResponse>>, ApiError> {
    let limit = query.limit.unwrap_or(50);
    let data = state.stats.get_song_stats(id, limit).await.map_err(|err| {
        let msg = err.to_string();
        if msg == "song_not_found" {
            ApiError::not_found(msg)
        } else {
            ApiError::internal(msg)
        }
    })?;
    Ok(Json(ApiResponse::ok(data)))
}

/// 聚合指定歌单、文件夹或专辑的收听统计与探索度。
///
/// # 参数
/// - `state`：应用状态
/// - `payload`：上下文与曲目 ID 集合
///
/// # 返回值
/// - `Result<Json<ApiResponse<ContextStatsResponse>>, ApiError>`：歌单/专辑统计
#[utoipa::path(
    post,
    path = "/api/stats/context",
    operation_id = "stats_context_summary",
    request_body = ContextStatsRequest,
    responses(
        (status = 200, description = "歌单或专辑收听统计", body = ApiResponse<ContextStatsResponse>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn context_stats(
    State(state): State<AppState>,
    Json(payload): Json<ContextStatsRequest>,
) -> Result<Json<ApiResponse<ContextStatsResponse>>, ApiError> {
    let data = state
        .stats
        .get_context_stats(
            payload.context_kind.trim(),
            payload.context_key.trim(),
            &payload.song_ids,
        )
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok(Json(ApiResponse::ok(data)))
}

/// 列出全部已登记听歌终端设备。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<Vec<ClientDeviceItem>>>, ApiError>`：设备列表
#[utoipa::path(
    get,
    path = "/api/devices",
    operation_id = "devices_list",
    responses(
        (status = 200, description = "已登记设备列表", body = ApiResponse<Vec<ClientDeviceItem>>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn list_devices(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Vec<ClientDeviceItem>>>, ApiError> {
    let items = state
        .stats
        .list_devices()
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok(Json(ApiResponse::ok(items)))
}

/// 注册终端设备或修改设备自定义昵称。
///
/// # 参数
/// - `state`：应用状态
/// - `device_id`：设备 ID
/// - `payload`：昵称与默认识别信息
///
/// # 返回值
/// - `Result<Json<ApiResponse<ClientDeviceItem>>, ApiError>`：更新后的设备条目
#[utoipa::path(
    put,
    path = "/api/devices/{device_id}",
    operation_id = "devices_upsert",
    params(("device_id" = String, Path, description = "设备唯一 ID")),
    request_body = UpdateDeviceRequest,
    responses(
        (status = 200, description = "设备信息已更新", body = ApiResponse<ClientDeviceItem>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn upsert_device(
    State(state): State<AppState>,
    Path(device_id): Path<String>,
    Json(payload): Json<UpdateDeviceRequest>,
) -> Result<Json<ApiResponse<ClientDeviceItem>>, ApiError> {
    let item = state
        .stats
        .upsert_device(UpsertDeviceInput {
            device_id,
            nickname: payload.nickname,
            default_name: payload.default_name,
            client_kind: payload.client_kind,
            platform: payload.platform,
            user_agent: payload.user_agent,
        })
        .await
        .map_err(|err| ApiError::invalid_request(err.to_string()))?;
    Ok(Json(ApiResponse::ok(item)))
}

/// 删除指定设备条目（保留历史播放事件中的设备名快照）。
///
/// # 参数
/// - `state`：应用状态
/// - `device_id`：设备 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<DeleteDeviceResponse>>, ApiError>`：删除结果
#[utoipa::path(
    delete,
    path = "/api/devices/{device_id}",
    operation_id = "devices_delete",
    params(("device_id" = String, Path, description = "设备唯一 ID")),
    responses(
        (status = 200, description = "删除完成", body = ApiResponse<DeleteDeviceResponse>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn delete_device(
    State(state): State<AppState>,
    Path(device_id): Path<String>,
) -> Result<Json<ApiResponse<DeleteDeviceResponse>>, ApiError> {
    let deleted = state
        .stats
        .delete_device(&device_id)
        .await
        .map_err(|err| ApiError::invalid_request(err.to_string()))?;
    Ok(Json(ApiResponse::ok(DeleteDeviceResponse {
        device_id,
        deleted,
    })))
}
