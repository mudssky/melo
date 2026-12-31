//! 类书源插件「发现页」HTTP 接口（排行榜、推荐歌单分类与详情、域名白名单封面安全代理）。

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::plugin::{
    DiscoverDetailRequest, DiscoverDetailResponse, DiscoverSheetTagsResponse,
    DiscoverSheetsRequest, DiscoverSheetsResponse, DiscoverTopListsResponse, PluginError,
};

/// 发现页无参查询请求（榜单分组 / 推荐歌单标签）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginDiscoverBaseRequest {
    /// 目标 `discover` 插件 ID。
    pub plugin_id: String,
    /// 是否跳过宿主缓存强制向插件重新拉取（默认 `false`）。
    #[serde(default)]
    pub force_refresh: bool,
}

/// 发现页榜单/歌单详情请求。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginDiscoverDetailApiRequest {
    /// 目标 `discover` 插件 ID。
    pub plugin_id: String,
    /// 榜单 ID 或歌单 ID。
    pub id: String,
    /// 可选页码（从 1 开始）。
    #[serde(default)]
    pub page: Option<u32>,
    /// 可选每页条数。
    #[serde(default)]
    pub limit: Option<u32>,
    /// 是否跳过宿主缓存强制重新拉取（默认 `false`）。
    #[serde(default)]
    pub force_refresh: bool,
}

/// 发现页推荐歌单分页请求。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PluginDiscoverSheetsApiRequest {
    /// 目标 `discover` 插件 ID。
    pub plugin_id: String,
    /// 可选分类标签。
    #[serde(default)]
    pub tag: Option<String>,
    /// 可选页码（从 1 开始）。
    #[serde(default)]
    pub page: Option<u32>,
    /// 可选每页条数。
    #[serde(default)]
    pub limit: Option<u32>,
    /// 是否跳过宿主缓存强制重新拉取（默认 `false`）。
    #[serde(default)]
    pub force_refresh: bool,
}

/// 插件封面图片代理查询参数。
#[derive(Debug, Clone, Deserialize, IntoParams)]
pub struct PluginImageProxyQuery {
    /// 待代理抓取的外部图片 URL（必须命中该插件 `permissions.domains` 白名单）。
    pub url: String,
}

fn map_discover_error(err: PluginError) -> ApiError {
    match err {
        PluginError::NotFound(id) => ApiError::not_found(format!("plugin_not_found: {id}")),
        PluginError::MissingCapability(msg) => ApiError::invalid_request(msg),
        PluginError::Permission(msg) => ApiError {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg,
            data: None,
        },
        PluginError::Timeout(ms) => ApiError {
            status: StatusCode::GATEWAY_TIMEOUT,
            code: 1504,
            msg: format!("plugin_timeout_after_{ms}ms"),
            data: None,
        },
        other => ApiError::internal(other.to_string()),
    }
}

/// 获取指定插件的排行榜分组列表（`getTopLists`）。
#[utoipa::path(
    post,
    path = "/api/plugins/discover/top-lists",
    request_body = PluginDiscoverBaseRequest,
    responses(
        (status = 200, description = "排行榜分组列表", body = crate::api::response::ApiResponse<DiscoverTopListsResponse>)
    )
)]
pub async fn discover_top_lists(
    State(state): State<AppState>,
    Json(req): Json<PluginDiscoverBaseRequest>,
) -> Result<Json<ApiResponse<DiscoverTopListsResponse>>, ApiError> {
    if req.plugin_id.trim().is_empty() {
        return Err(ApiError::invalid_request("plugin_id_is_required"));
    }
    let resp = state
        .plugins
        .discover_top_lists(req.plugin_id.trim(), req.force_refresh)
        .await
        .map_err(map_discover_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 获取指定插件的单个排行榜详情与曲目列表（`getTopListDetail`）。
#[utoipa::path(
    post,
    path = "/api/plugins/discover/top-lists/detail",
    request_body = PluginDiscoverDetailApiRequest,
    responses(
        (status = 200, description = "排行榜详情与曲目列表", body = crate::api::response::ApiResponse<DiscoverDetailResponse>)
    )
)]
pub async fn discover_top_list_detail(
    State(state): State<AppState>,
    Json(req): Json<PluginDiscoverDetailApiRequest>,
) -> Result<Json<ApiResponse<DiscoverDetailResponse>>, ApiError> {
    if req.plugin_id.trim().is_empty() || req.id.trim().is_empty() {
        return Err(ApiError::invalid_request("plugin_id_and_id_required"));
    }
    let resp = state
        .plugins
        .discover_top_list_detail(
            req.plugin_id.trim(),
            &DiscoverDetailRequest {
                id: req.id.trim().to_string(),
                page: req.page,
                limit: req.limit,
            },
            req.force_refresh,
        )
        .await
        .map_err(map_discover_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 获取指定插件的推荐歌单分类标签（`getRecommendSheetTags`）。
#[utoipa::path(
    post,
    path = "/api/plugins/discover/sheets/tags",
    request_body = PluginDiscoverBaseRequest,
    responses(
        (status = 200, description = "推荐歌单分类标签", body = crate::api::response::ApiResponse<DiscoverSheetTagsResponse>)
    )
)]
pub async fn discover_sheet_tags(
    State(state): State<AppState>,
    Json(req): Json<PluginDiscoverBaseRequest>,
) -> Result<Json<ApiResponse<DiscoverSheetTagsResponse>>, ApiError> {
    if req.plugin_id.trim().is_empty() {
        return Err(ApiError::invalid_request("plugin_id_is_required"));
    }
    let resp = state
        .plugins
        .discover_sheet_tags(req.plugin_id.trim(), req.force_refresh)
        .await
        .map_err(map_discover_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 按分类分页获取指定插件的推荐歌单列表（`getRecommendSheets`）。
#[utoipa::path(
    post,
    path = "/api/plugins/discover/sheets",
    request_body = PluginDiscoverSheetsApiRequest,
    responses(
        (status = 200, description = "推荐歌单分页列表", body = crate::api::response::ApiResponse<DiscoverSheetsResponse>)
    )
)]
pub async fn discover_sheets(
    State(state): State<AppState>,
    Json(req): Json<PluginDiscoverSheetsApiRequest>,
) -> Result<Json<ApiResponse<DiscoverSheetsResponse>>, ApiError> {
    if req.plugin_id.trim().is_empty() {
        return Err(ApiError::invalid_request("plugin_id_is_required"));
    }
    let resp = state
        .plugins
        .discover_sheets(
            req.plugin_id.trim(),
            &DiscoverSheetsRequest {
                tag: req.tag.filter(|s| !s.trim().is_empty()),
                page: req.page,
                limit: req.limit,
            },
            req.force_refresh,
        )
        .await
        .map_err(map_discover_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 获取指定插件的推荐歌单详情与曲目列表（`getSheetDetail`）。
#[utoipa::path(
    post,
    path = "/api/plugins/discover/sheets/detail",
    request_body = PluginDiscoverDetailApiRequest,
    responses(
        (status = 200, description = "推荐歌单详情与曲目列表", body = crate::api::response::ApiResponse<DiscoverDetailResponse>)
    )
)]
pub async fn discover_sheet_detail(
    State(state): State<AppState>,
    Json(req): Json<PluginDiscoverDetailApiRequest>,
) -> Result<Json<ApiResponse<DiscoverDetailResponse>>, ApiError> {
    if req.plugin_id.trim().is_empty() || req.id.trim().is_empty() {
        return Err(ApiError::invalid_request("plugin_id_and_id_required"));
    }
    let resp = state
        .plugins
        .discover_sheet_detail(
            req.plugin_id.trim(),
            &DiscoverDetailRequest {
                id: req.id.trim().to_string(),
                page: req.page,
                limit: req.limit,
            },
            req.force_refresh,
        )
        .await
        .map_err(map_discover_error)?;
    Ok(Json(ApiResponse::ok(resp)))
}

/// 受插件 `permissions.domains` 白名单约束的发现页封面图片安全代理（防防盗链与 SSRF）。
#[utoipa::path(
    get,
    path = "/api/plugins/{id}/image",
    params(
        ("id" = String, Path, description = "插件 ID"),
        PluginImageProxyQuery
    ),
    responses(
        (status = 200, description = "代理获取的图片二进制内容"),
        (status = 403, description = "目标图片 URL 不在插件声明的域名白名单内")
    )
)]
pub async fn proxy_plugin_image(
    State(state): State<AppState>,
    Path(plugin_id): Path<String>,
    Query(query): Query<PluginImageProxyQuery>,
) -> Result<Response, ApiError> {
    let url = query.url.trim();
    if url.is_empty() {
        return Err(ApiError::invalid_request("image_url_is_required"));
    }
    let bridge = state
        .plugins
        .http_bridge_for(plugin_id.trim())
        .map_err(map_discover_error)?;
    let fetched = bridge
        .fetch_image_bytes(url, 5 * 1024 * 1024)
        .await
        .map_err(map_discover_error)?;

    let response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, fetched.mime)
        .header(header::CACHE_CONTROL, "public, max-age=3600")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(axum::body::Body::from(fetched.bytes))
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok(response.into_response())
}
