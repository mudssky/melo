use axum::{
    Json,
    body::{Body, Bytes},
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::fonts::{CustomFontListResponse, CustomFontRecord, UserPreferenceRecord};

/// 上传自定义字体时的可选查询参数（文件字节直接放于 HTTP Body，省去 Base64 膨胀）。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct UploadFontQuery {
    /// 可选自定义展示名（留空时自动从 `filename` 推导）。
    pub name: Option<String>,
    /// 可选原始文件名（用于推导展示名）。
    pub filename: Option<String>,
}

/// 删除自定义字体响应体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeleteCustomFontResponse {
    /// 已删除的字体 ID。
    pub id: i64,
    /// 是否实际删除成功。
    pub deleted: bool,
}

/// 查询通用跨端用户偏好响应体（未配置时返回 `found: false`，避免控制台 404 噪音）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UserPreferenceResponse {
    /// 该命名空间是否已持久化偏好。
    pub found: bool,
    /// 已保存的偏好快照（未保存时为 `null`）。
    pub preference: Option<UserPreferenceRecord>,
}

/// 更新通用跨端用户偏好请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpsertUserPreferenceRequest {
    /// JSON 对象载荷（如 `player_skin` 完整外观与歌词字体设置）。
    pub payload: serde_json::Value,
}

/// 列出所有已入库的自定义字体及可按需拉取的精选免费开源字体目录。
///
/// # 参数
/// - `state`：应用状态
///
/// # 返回值
/// - `Result<Json<ApiResponse<CustomFontListResponse>>, ApiError>`：已入库字体与开源目录
#[utoipa::path(
    get,
    path = "/api/fonts",
    operation_id = "fonts_list",
    responses(
        (status = 200, description = "自定义字体与精选开源目录", body = crate::api::response::ApiResponse<CustomFontListResponse>)
    ),
    security(("bearerAuth" = []))
)]
pub async fn list_fonts(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<CustomFontListResponse>>, ApiError> {
    let data = state.fonts.list_fonts().await?;
    Ok(Json(ApiResponse::ok(data)))
}

/// 上传个人歌词字体（支持 `.woff2` / `.ttf` / `.otf`，严格魔数校验，最大 32 MiB，内容寻址存入 `BlobStore`）。
///
/// # 参数
/// - `state`：应用状态
/// - `query`：可选显示名与文件名
/// - `bytes`：字体原始字节流
///
/// # 返回值
/// - `Result<Json<ApiResponse<CustomFontRecord>>, ApiError>`：已保存的自定义字体记录
#[utoipa::path(
    post,
    path = "/api/fonts",
    operation_id = "fonts_upload",
    params(UploadFontQuery),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "字体文件原始二进制（.woff2 / .ttf / .otf，最大 32 MiB）"),
    responses(
        (status = 200, description = "字体上传并入库成功", body = crate::api::response::ApiResponse<CustomFontRecord>),
        (status = 400, description = "字体格式不受支持、空文件或超过大小上限")
    ),
    security(("bearerAuth" = []))
)]
pub async fn upload_font(
    State(state): State<AppState>,
    Query(query): Query<UploadFontQuery>,
    bytes: Bytes,
) -> Result<Json<ApiResponse<CustomFontRecord>>, ApiError> {
    let saved = state
        .fonts
        .upload_font(query.name.as_deref(), query.filename.as_deref(), &bytes)
        .await
        .map_err(map_font_error)?;
    Ok(Json(ApiResponse::ok(saved)))
}

/// 读取已入库自定义字体的原始字节（不可变强缓存 + `ETag` / `304` 协商）。
///
/// # 参数
/// - `state`：应用状态
/// - `id`：自定义字体 ID
/// - `headers`：请求头（读取 `If-None-Match`）
///
/// # 返回值
/// - `Result<Response, ApiError>`：字体二进制流或 `304 Not Modified`
#[utoipa::path(
    get,
    path = "/api/fonts/{id}/file",
    operation_id = "fonts_file",
    params(("id" = i64, Path, description = "自定义字体 ID")),
    responses(
        (status = 200, description = "字体文件二进制流", content_type = "font/woff2"),
        (status = 304, description = "命中强缓存 ETag 未变更"),
        (status = 404, description = "字体不存在")
    ),
    security(("bearerAuth" = []))
)]
pub async fn serve_font_file(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some(meta) = state.fonts.get_font(id).await? else {
        return Err(ApiError::not_found("font_not_found"));
    };

    let etag = format!("\"font-{}\"", meta.blob_sha256);
    let cache_control = "public, max-age=31536000, immutable";
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|candidate| candidate.trim() == etag)
    {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [
                (
                    header::ETAG,
                    HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("")),
                ),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static(cache_control),
                ),
            ],
        )
            .into_response());
    }

    let Some((_font, blob, bytes)) = state.fonts.read_font_file(id).await? else {
        return Err(ApiError::not_found("font_blob_missing"));
    };
    let content_type = HeaderValue::from_str(&blob.mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let total = bytes.len().to_string();

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::ETAG,
                HeaderValue::from_str(&etag).unwrap_or_else(|_| HeaderValue::from_static("")),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            ),
            (
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&total).unwrap_or_else(|_| HeaderValue::from_static("0")),
            ),
        ],
        Body::from(bytes),
    )
        .into_response())
}

/// 删除指定自定义字体（底层无引用 Blob 将由孤儿 GC 安全回收）。
///
/// # 参数
/// - `state`：应用状态
/// - `id`：自定义字体 ID
///
/// # 返回值
/// - `Result<Json<ApiResponse<DeleteCustomFontResponse>>, ApiError>`：删除结果
#[utoipa::path(
    delete,
    path = "/api/fonts/{id}",
    operation_id = "fonts_delete",
    params(("id" = i64, Path, description = "自定义字体 ID")),
    responses(
        (status = 200, description = "自定义字体已删除", body = crate::api::response::ApiResponse<DeleteCustomFontResponse>),
        (status = 404, description = "字体不存在")
    ),
    security(("bearerAuth" = []))
)]
pub async fn delete_font(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<DeleteCustomFontResponse>>, ApiError> {
    let deleted = state.fonts.delete_font(id).await?;
    if !deleted {
        return Err(ApiError::not_found("font_not_found"));
    }
    Ok(Json(ApiResponse::ok(DeleteCustomFontResponse {
        id,
        deleted: true,
    })))
}

/// 从内置白名单精选开源目录按需拉取字体并存入本地 `BlobStore`。
///
/// # 参数
/// - `state`：应用状态
/// - `key`：开源目录键（如 `lxgw-wenkai` / `noto-serif-sc` / `smiley-sans`）
///
/// # 返回值
/// - `Result<Json<ApiResponse<CustomFontRecord>>, ApiError>`：入库后的字体记录
#[utoipa::path(
    post,
    path = "/api/fonts/catalog/{key}/install",
    operation_id = "fonts_install_catalog",
    params(("key" = String, Path, description = "精选开源字体目录键")),
    responses(
        (status = 200, description = "开源字体拉取并入库成功", body = crate::api::response::ApiResponse<CustomFontRecord>),
        (status = 404, description = "目录项不存在"),
        (status = 400, description = "下载失败或校验未通过")
    ),
    security(("bearerAuth" = []))
)]
pub async fn install_catalog_font(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<ApiResponse<CustomFontRecord>>, ApiError> {
    let saved = state
        .fonts
        .install_catalog_font(&key, None)
        .await
        .map_err(map_font_error)?;
    Ok(Json(ApiResponse::ok(saved)))
}

/// 读取指定命名空间的通用跨端用户偏好（如 `player_skin`）。
///
/// # 参数
/// - `state`：应用状态
/// - `namespace`：偏好命名空间
///
/// # 返回值
/// - `Result<Json<ApiResponse<UserPreferenceResponse>>, ApiError>`：偏好查询结果
#[utoipa::path(
    get,
    path = "/api/user/preferences/{namespace}",
    operation_id = "user_preferences_get",
    params(("namespace" = String, Path, description = "偏好命名空间（如 player_skin）")),
    responses(
        (status = 200, description = "用户偏好快照（未保存时 found=false）", body = crate::api::response::ApiResponse<UserPreferenceResponse>),
        (status = 400, description = "命名空间格式非法")
    ),
    security(("bearerAuth" = []))
)]
pub async fn get_user_preference(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
) -> Result<Json<ApiResponse<UserPreferenceResponse>>, ApiError> {
    let preference = state
        .fonts
        .get_user_preference(&namespace)
        .await
        .map_err(map_font_error)?;
    Ok(Json(ApiResponse::ok(UserPreferenceResponse {
        found: preference.is_some(),
        preference,
    })))
}

/// 保存或更新指定命名空间的通用跨端用户偏好 JSON。
///
/// # 参数
/// - `state`：应用状态
/// - `namespace`：偏好命名空间
/// - `req`：偏好 JSON 对象载荷
///
/// # 返回值
/// - `Result<Json<ApiResponse<UserPreferenceRecord>>, ApiError>`：保存后的偏好记录
#[utoipa::path(
    put,
    path = "/api/user/preferences/{namespace}",
    operation_id = "user_preferences_upsert",
    params(("namespace" = String, Path, description = "偏好命名空间（如 player_skin）")),
    request_body = UpsertUserPreferenceRequest,
    responses(
        (status = 200, description = "用户偏好已保存", body = crate::api::response::ApiResponse<UserPreferenceRecord>),
        (status = 400, description = "命名空间或载荷非法")
    ),
    security(("bearerAuth" = []))
)]
pub async fn upsert_user_preference(
    State(state): State<AppState>,
    Path(namespace): Path<String>,
    Json(req): Json<UpsertUserPreferenceRequest>,
) -> Result<Json<ApiResponse<UserPreferenceRecord>>, ApiError> {
    let saved = state
        .fonts
        .upsert_user_preference(&namespace, req.payload)
        .await
        .map_err(map_font_error)?;
    Ok(Json(ApiResponse::ok(saved)))
}

fn map_font_error(err: crate::core::error::MeloError) -> ApiError {
    let msg = err.to_string();
    if msg.starts_with("catalog_font_not_found") {
        return ApiError::not_found(msg);
    }
    if msg.starts_with("font_file_")
        || msg.starts_with("unsupported_font_format")
        || msg.starts_with("invalid_preference_namespace")
        || msg.starts_with("preference_payload_")
        || msg.starts_with("font_catalog_download_failed")
    {
        return ApiError::invalid_request(msg);
    }
    ApiError::from(err)
}
