use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::repository::LibraryRootRecord;
use crate::domain::library::scanner::{ScanMode, ScanOptions, ScanProgressSnapshot};

/// 曲库根目录列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LibraryRootListResponse {
    /// 已注册的曲库根目录列表。
    pub items: Vec<LibraryRootRecord>,
}

/// 新增曲库根目录请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateLibraryRootRequest {
    /// 宿主机/服务端可见的绝对目录路径。
    pub path: String,
    /// 可选展示名称。
    pub name: Option<String>,
    /// 是否开启该目录只读保护（禁止内嵌标签/封面/歌词写回）。
    #[serde(default)]
    pub read_only: bool,
    /// 是否参与全库扫描（默认 true）。
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 是否启用该目录持续自动刮削（默认 false）。
    #[serde(default)]
    pub auto_scrape_enabled: bool,
    /// 是否仅对开启后新入库曲目自动刮削（避免触碰历史老歌，默认 false）。
    #[serde(default)]
    pub auto_scrape_only_new: bool,
}

/// 更新曲库根目录请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateLibraryRootRequest {
    /// 可选整库迁移重绑的新绝对目录路径（保留原有 `songs.id` 及全部歌单/偏好关联）。
    #[serde(default)]
    pub path: Option<String>,
    /// 可选更新展示名称（空字符串清空）。
    pub name: Option<String>,
    /// 可选更新只读保护开关。
    pub read_only: Option<bool>,
    /// 可选更新启用开关。
    pub enabled: Option<bool>,
    /// 可选更新目录级持续自动刮削开关。
    #[serde(default)]
    pub auto_scrape_enabled: Option<bool>,
    /// 可选更新是否仅对开启后新入库曲目生效。
    #[serde(default)]
    pub auto_scrape_only_new: Option<bool>,
}

/// 删除曲库根目录查询参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct DeleteLibraryRootQuery {
    /// 是否一并清理该目录下已索引歌曲（默认 false，绝不删除磁盘原文件）。
    #[serde(default)]
    pub prune_songs: bool,
}

/// 删除曲库根目录响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeleteLibraryRootResponse {
    /// 被删除的根目录 ID。
    pub id: i64,
    /// 同步从数据库移除的歌曲索引数。
    pub pruned_songs: u64,
}

/// 启动后台增量/全量扫描请求体。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct StartLibraryScanRequest {
    /// 可选指定单个根目录 ID；与 `path` 均留空时扫描全部已启用的根目录。
    pub root_id: Option<i64>,
    /// 可选指定临时扫描路径（若尚未注册且 `register_root = true` 则自动登记）。
    pub path: Option<String>,
    /// 扫描模式（`incremental` | `full`，默认 `incremental`）。
    #[serde(default)]
    pub mode: ScanMode,
    /// 扫描结束后是否清理磁盘缺失的失效索引（默认 true，受掉盘保护约束）。
    #[serde(default = "default_true")]
    pub prune_missing: bool,
    /// 当传入 `path` 时是否同步登记为持久化根目录（默认 false）。
    #[serde(default)]
    pub register_root: bool,
}

/// 取消扫描响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CancelLibraryScanResponse {
    /// 是否成功向运行中的任务发出取消信号。
    pub cancelled: bool,
}

/// 后台扫描状态查询响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LibraryScanStatusResponse {
    /// 当前是否正在执行扫描。
    pub running: bool,
    /// 当前或最近一次扫描快照（从未扫描过时为 `None`）。
    pub job: Option<ScanProgressSnapshot>,
}

use crate::core::util::default_true;

/// 列出全部已注册的曲库根目录。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRootListResponse>>, ApiError>`：根目录列表
#[utoipa::path(
    get,
    path = "/api/library/roots",
    responses(
        (status = 200, description = "曲库根目录列表", body = crate::api::response::ApiResponse<LibraryRootListResponse>)
    )
)]
pub async fn list_roots(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<LibraryRootListResponse>>, ApiError> {
    let items = state
        .library
        .repository()
        .list_library_roots()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(LibraryRootListResponse { items })))
}

/// 注册或更新一个曲库根目录。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：根目录参数
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRootRecord>>, ApiError>`：已持久化的根目录记录
#[utoipa::path(
    post,
    path = "/api/library/roots",
    request_body = CreateLibraryRootRequest,
    responses(
        (status = 200, description = "已注册或更新的曲库根目录", body = crate::api::response::ApiResponse<LibraryRootRecord>),
        (status = 400, description = "路径无效或不存在")
    )
)]
pub async fn create_root(
    State(state): State<AppState>,
    Json(request): Json<CreateLibraryRootRequest>,
) -> Result<Json<ApiResponse<LibraryRootRecord>>, ApiError> {
    let raw = request.path.trim();
    if raw.is_empty() {
        return Err(ApiError::invalid_request("library_root_path_empty"));
    }
    let path_obj = std::path::Path::new(raw);
    if !path_obj.exists() || !path_obj.is_dir() {
        return Err(ApiError::invalid_request("library_root_path_not_directory"));
    }
    let mut record = state
        .library
        .repository()
        .upsert_library_root(
            raw,
            request.name.as_deref(),
            request.read_only,
            request.enabled,
            false,
        )
        .await
        .map_err(ApiError::from)?;
    if request.auto_scrape_enabled || request.auto_scrape_only_new {
        record = state
            .library
            .repository()
            .update_library_root_auto_scrape(
                record.id,
                Some(request.auto_scrape_enabled),
                Some(request.auto_scrape_only_new),
            )
            .await
            .map_err(ApiError::from)?;
    }
    Ok(Json(ApiResponse::ok(record)))
}

/// 更新指定曲库根目录的名称、只读保护或启用状态。
///
/// # 参数
/// - `state`：应用状态
/// - `root_id`：根目录 ID
/// - `request`：更新内容
///
/// # 返回值
/// - `Result<Json<ApiResponse<LibraryRootRecord>>, ApiError>`：更新后的根目录
#[utoipa::path(
    patch,
    path = "/api/library/roots/{id}",
    params(("id" = i64, Path, description = "曲库根目录 ID")),
    request_body = UpdateLibraryRootRequest,
    responses(
        (status = 200, description = "更新后的曲库根目录", body = crate::api::response::ApiResponse<LibraryRootRecord>),
        (status = 404, description = "根目录不存在")
    )
)]
pub async fn update_root(
    State(state): State<AppState>,
    Path(root_id): Path<i64>,
    Json(request): Json<UpdateLibraryRootRequest>,
) -> Result<Json<ApiResponse<LibraryRootRecord>>, ApiError> {
    let path_update = match request.path.as_deref() {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(ApiError::invalid_request("library_root_path_empty"));
            }
            let path_obj = std::path::Path::new(trimmed);
            if !path_obj.exists() || !path_obj.is_dir() {
                return Err(ApiError::invalid_request("library_root_path_not_directory"));
            }
            Some(trimmed)
        }
        None => None,
    };
    let name_update = request.name.as_deref().map(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    });
    let mut record = state
        .library
        .repository()
        .update_library_root(
            root_id,
            path_update,
            name_update,
            request.read_only,
            request.enabled,
        )
        .await?;
    if request.auto_scrape_enabled.is_some() || request.auto_scrape_only_new.is_some() {
        record = state
            .library
            .repository()
            .update_library_root_auto_scrape(
                root_id,
                request.auto_scrape_enabled,
                request.auto_scrape_only_new,
            )
            .await
            .map_err(ApiError::from)?;
    }
    Ok(Json(ApiResponse::ok(record)))
}

/// 删除一个已注册曲库根目录（可选清理其下歌曲索引，绝不删除磁盘原文件）。
///
/// # 参数
/// - `state`：应用状态
/// - `root_id`：根目录 ID
/// - `query`：是否同步清理歌曲索引
///
/// # 返回值
/// - `Result<Json<ApiResponse<DeleteLibraryRootResponse>>, ApiError>`：删除结果
#[utoipa::path(
    delete,
    path = "/api/library/roots/{id}",
    params(
        ("id" = i64, Path, description = "曲库根目录 ID"),
        DeleteLibraryRootQuery
    ),
    responses(
        (status = 200, description = "已删除曲库根目录", body = crate::api::response::ApiResponse<DeleteLibraryRootResponse>),
        (status = 404, description = "根目录不存在")
    )
)]
pub async fn delete_root(
    State(state): State<AppState>,
    Path(root_id): Path<i64>,
    Query(query): Query<DeleteLibraryRootQuery>,
) -> Result<Json<ApiResponse<DeleteLibraryRootResponse>>, ApiError> {
    let pruned_songs = state
        .library
        .repository()
        .delete_library_root(root_id, query.prune_songs)
        .await?;
    Ok(Json(ApiResponse::ok(DeleteLibraryRootResponse {
        id: root_id,
        pruned_songs,
    })))
}

/// 启动非阻塞后台曲库扫描任务（支持按根目录 ID、指定路径或全部已启用目录执行增量/全量扫描）。
///
/// # 参数
/// - `state`：应用状态
/// - `request`：扫描启动参数
///
/// # 返回值
/// - `Result<(StatusCode, Json<ApiResponse<ScanProgressSnapshot>>), ApiError>`：202 与初始任务快照
#[utoipa::path(
    post,
    path = "/api/library/scan/start",
    request_body = StartLibraryScanRequest,
    responses(
        (status = 202, description = "后台扫描任务已启动", body = crate::api::response::ApiResponse<ScanProgressSnapshot>),
        (status = 409, description = "已有扫描任务正在运行"),
        (status = 400, description = "没有可扫描的有效根目录")
    )
)]
pub async fn start_scan_job(
    State(state): State<AppState>,
    Json(request): Json<StartLibraryScanRequest>,
) -> Result<(StatusCode, Json<ApiResponse<ScanProgressSnapshot>>), ApiError> {
    let target_roots: Vec<std::path::PathBuf> = if let Some(root_id) = request.root_id {
        let root = state
            .library
            .repository()
            .get_library_root(root_id)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::not_found(format!("library_root_not_found:{root_id}")))?;
        vec![std::path::PathBuf::from(root.path)]
    } else if let Some(path) = request
        .path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if request.register_root {
            if !std::path::Path::new(path).is_dir() {
                return Err(ApiError::invalid_request("library_root_path_not_directory"));
            }
            state
                .library
                .repository()
                .register_library_root_if_absent(path)
                .await?;
        }
        vec![std::path::PathBuf::from(path)]
    } else {
        let roots = state
            .library
            .repository()
            .list_library_roots()
            .await
            .map_err(ApiError::from)?;
        roots
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| std::path::PathBuf::from(r.path))
            .collect()
    };

    if target_roots.is_empty() {
        return Err(ApiError::invalid_request("no_enabled_library_roots"));
    }

    let concurrency = state
        .library
        .repository()
        .get_server_runtime_config()
        .await
        .map(|c| c.scan_concurrency)
        .unwrap_or(state.settings.library.scan_concurrency);
    let options = ScanOptions {
        mode: request.mode,
        prune_missing: request.prune_missing,
        concurrency,
    };

    let snapshot = state.scan_manager.start_background_scan(
        state.library.clone(),
        Some(state.runtime_tasks_store()),
        target_roots,
        options,
    )?;

    Ok((StatusCode::ACCEPTED, Json(ApiResponse::ok(snapshot))))
}

/// 查询当前或最近一次后台曲库扫描任务的进度与错误摘要。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<LibraryScanStatusResponse>>`：扫描状态快照
#[utoipa::path(
    get,
    path = "/api/library/scan/status",
    responses(
        (status = 200, description = "后台扫描任务状态", body = crate::api::response::ApiResponse<LibraryScanStatusResponse>)
    )
)]
pub async fn scan_status(
    State(state): State<AppState>,
) -> Json<ApiResponse<LibraryScanStatusResponse>> {
    Json(ApiResponse::ok(LibraryScanStatusResponse {
        running: state.scan_manager.is_running(),
        job: state.scan_manager.snapshot(),
    }))
}

/// 取消当前正在运行的后台曲库扫描任务。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Json<ApiResponse<CancelLibraryScanResponse>>`：取消结果
#[utoipa::path(
    post,
    path = "/api/library/scan/cancel",
    responses(
        (status = 200, description = "取消扫描信号已发送", body = crate::api::response::ApiResponse<CancelLibraryScanResponse>)
    )
)]
pub async fn cancel_scan(
    State(state): State<AppState>,
) -> Json<ApiResponse<CancelLibraryScanResponse>> {
    Json(ApiResponse::ok(CancelLibraryScanResponse {
        cancelled: state.scan_manager.cancel(),
    }))
}
