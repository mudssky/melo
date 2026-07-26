use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::core::model::runtime_task::RuntimeTaskSnapshot;
use crate::daemon::app::AppState;

/// 当前运行时任务查询响应（单槽 store）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TasksCurrentResponse {
    /// 当前活动任务；无任务时为 null。
    pub task: Option<RuntimeTaskSnapshot>,
}

/// 返回当前 runtime task 快照（与 TUI/Web 同源 store）。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<TasksCurrentResponse>>, ApiError>`：当前任务或 null
#[utoipa::path(
    get,
    path = "/api/tasks/current",
    responses(
        (status = 200, description = "当前 runtime task", body = crate::api::response::ApiResponse<TasksCurrentResponse>),
        (status = 401, description = "未授权", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 500, description = "读取失败", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn current(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<TasksCurrentResponse>>, ApiError> {
    Ok(Json(ApiResponse::ok(TasksCurrentResponse {
        task: state.runtime_tasks().current(),
    })))
}
