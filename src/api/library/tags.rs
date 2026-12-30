use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::api::error::ApiError;
use crate::api::response::ApiResponse;
use crate::daemon::app::AppState;
use crate::domain::library::query::{SortOrder, TrackSortBy};
use crate::domain::library::tags::{
    BatchAssignTagsRequest, BatchAssignTagsResponse, CreateTagRequest, CustomFieldItem,
    CustomFieldKeySummary, EmbedSongAllResult, EnrichedSongQueryResponse, MergeTagsRequest,
    MergeTagsResponse, ModifySongsRequest, ModifySongsResponse, TagSummary, UpdateTagRequest,
    batch_assign_tags, create_tag, delete_tag, embed_song_all_to_audio, get_song_custom_fields,
    get_song_tags, list_custom_field_keys, list_tags, merge_tags, modify_library_songs,
    query_songs_enriched, set_song_custom_fields, set_song_tags, update_tag,
};

/// 标签词典查询参数。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct TagListQuery {
    /// 可选模糊搜索关键词（如 `Vtuber`、`日`）。
    pub q: Option<String>,
}

/// 标签词典列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TagListResponse {
    /// 按曲目引用数倒序排列的标签词典项。
    pub items: Vec<TagSummary>,
}

/// 删除标签响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeleteTagResponse {
    /// 被删除的标签 ID。
    pub deleted_id: i64,
}

/// 替换单曲自定义标签请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SetSongTagsRequest {
    /// 歌曲的最新标签名列表（不存在时自动加入标签词典）。
    #[serde(default)]
    pub tags: Vec<String>,
}

/// 单曲自定义 KV 字段列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SongCustomFieldsResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 自定义 KV 字段列表。
    pub items: Vec<CustomFieldItem>,
}

/// 替换单曲自定义 KV 字段请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SetSongCustomFieldsRequest {
    /// 最新自定义 KV 映射（值为空字符串时自动删除对应键）。
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
}

/// 已发现自定义字段键列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CustomFieldKeysResponse {
    /// 按曲目使用频次倒序排列的自定义字段键与高频示例值。
    pub items: Vec<CustomFieldKeySummary>,
}

/// 增强曲库检索查询参数（供 `melo library ls` 与智能拉歌构造器实时预览共用）。
#[derive(Debug, Clone, Default, Deserialize, IntoParams)]
pub struct EnrichedLibraryQuery {
    /// SmartQuery 查询字符串（为空返回全库）。
    #[serde(default)]
    pub query: Option<String>,
    /// 排序维度（支持 `default` / `added_at` / `file_mtime` / `title` / `artist` / `rating` / `duration` / `path` / `bpm`）。
    #[serde(default)]
    pub sort_by: Option<TrackSortBy>,
    /// 排序方向（`asc` 或 `desc`）。
    #[serde(default)]
    pub sort_order: Option<SortOrder>,
    /// 返回条数上限（默认 60，最大 500）。
    #[serde(default)]
    pub limit: Option<u32>,
    /// 跳过条数（默认 0）。
    #[serde(default)]
    pub offset: Option<u32>,
}

/// 列出或模糊搜索曲库自定义标签词典（按曲目引用数倒序，便于搜索复用）。
#[utoipa::path(
    get,
    path = "/api/library/tags",
    params(TagListQuery),
    responses(
        (status = 200, description = "标签词典列表", body = crate::api::response::ApiResponse<TagListResponse>)
    )
)]
pub async fn list_library_tags(
    State(state): State<AppState>,
    Query(query): Query<TagListQuery>,
) -> Result<Json<ApiResponse<TagListResponse>>, ApiError> {
    let items = list_tags(&state.settings, query.q.as_deref())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(TagListResponse { items })))
}

/// 创建（或幂等获取）自定义标签词典条目。
#[utoipa::path(
    post,
    path = "/api/library/tags",
    request_body = CreateTagRequest,
    responses(
        (status = 200, description = "已创建或已存在的标签", body = crate::api::response::ApiResponse<TagSummary>),
        (status = 400, description = "标签名无效", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn create_library_tag(
    State(state): State<AppState>,
    Json(payload): Json<CreateTagRequest>,
) -> Result<Json<ApiResponse<TagSummary>>, ApiError> {
    let tag = create_tag(&state.settings, &payload)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(tag)))
}

/// 重命名、配色或修改自定义标签备注。
#[utoipa::path(
    patch,
    path = "/api/library/tags/{id}",
    params(("id" = i64, Path, description = "标签 ID")),
    request_body = UpdateTagRequest,
    responses(
        (status = 200, description = "更新后的标签", body = crate::api::response::ApiResponse<TagSummary>),
        (status = 404, description = "标签不存在", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 409, description = "目标名称已存在冲突", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn update_library_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateTagRequest>,
) -> Result<Json<ApiResponse<TagSummary>>, ApiError> {
    let tag = update_tag(&state.settings, id, &payload)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(tag)))
}

/// 删除标签词典条目及其曲目关联（不改动歌曲与原音频）。
#[utoipa::path(
    delete,
    path = "/api/library/tags/{id}",
    params(("id" = i64, Path, description = "标签 ID")),
    responses(
        (status = 200, description = "删除成功", body = crate::api::response::ApiResponse<DeleteTagResponse>),
        (status = 404, description = "标签不存在", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn delete_library_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ApiResponse<DeleteTagResponse>>, ApiError> {
    delete_tag(&state.settings, id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(DeleteTagResponse { deleted_id: id })))
}

/// 无损合并同义标签（将源标签下的全部曲目迁入目标标签并移除源标签）。
#[utoipa::path(
    post,
    path = "/api/library/tags/merge",
    request_body = MergeTagsRequest,
    responses(
        (status = 200, description = "合并成功", body = crate::api::response::ApiResponse<MergeTagsResponse>),
        (status = 400, description = "参数无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "标签不存在", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn merge_library_tags(
    State(state): State<AppState>,
    Json(payload): Json<MergeTagsRequest>,
) -> Result<Json<ApiResponse<MergeTagsResponse>>, ApiError> {
    let res = merge_tags(&state.settings, &payload)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(res)))
}

/// 批量为多首曲目追加或移除标签。
#[utoipa::path(
    post,
    path = "/api/library/tags/batch-assign",
    request_body = BatchAssignTagsRequest,
    responses(
        (status = 200, description = "批量打标结果", body = crate::api::response::ApiResponse<BatchAssignTagsResponse>)
    )
)]
pub async fn batch_assign_library_tags(
    State(state): State<AppState>,
    Json(payload): Json<BatchAssignTagsRequest>,
) -> Result<Json<ApiResponse<BatchAssignTagsResponse>>, ApiError> {
    let res = batch_assign_tags(&state.settings, &payload)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(res)))
}

/// 查询单首歌曲关联的自定义标签列表。
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/custom-tags",
    params(("id" = i64, Path, description = "歌曲 ID")),
    responses(
        (status = 200, description = "单曲标签列表", body = crate::api::response::ApiResponse<TagListResponse>)
    )
)]
pub async fn get_song_custom_tags_api(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
) -> Result<Json<ApiResponse<TagListResponse>>, ApiError> {
    let items = get_song_tags(&state.settings, song_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(TagListResponse { items })))
}

/// 整体更新单首歌曲的自定义标签集合（自动将新标签入词典）。
#[utoipa::path(
    put,
    path = "/api/library/songs/{id}/custom-tags",
    params(("id" = i64, Path, description = "歌曲 ID")),
    request_body = SetSongTagsRequest,
    responses(
        (status = 200, description = "更新后的单曲标签", body = crate::api::response::ApiResponse<TagListResponse>),
        (status = 404, description = "歌曲不存在", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn set_song_custom_tags_api(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Json(payload): Json<SetSongTagsRequest>,
) -> Result<Json<ApiResponse<TagListResponse>>, ApiError> {
    let items = set_song_tags(&state.settings, song_id, &payload.tags)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(TagListResponse { items })))
}

/// 查询单首歌曲的自定义 KV 灵活字段列表。
#[utoipa::path(
    get,
    path = "/api/library/songs/{id}/custom-fields",
    params(("id" = i64, Path, description = "歌曲 ID")),
    responses(
        (status = 200, description = "单曲自定义字段", body = crate::api::response::ApiResponse<SongCustomFieldsResponse>)
    )
)]
pub async fn get_song_custom_fields_api(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
) -> Result<Json<ApiResponse<SongCustomFieldsResponse>>, ApiError> {
    let items = get_song_custom_fields(&state.settings, song_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(SongCustomFieldsResponse {
        song_id,
        items,
    })))
}

/// 整体更新单首歌曲的自定义 KV 灵活字段。
#[utoipa::path(
    put,
    path = "/api/library/songs/{id}/custom-fields",
    params(("id" = i64, Path, description = "歌曲 ID")),
    request_body = SetSongCustomFieldsRequest,
    responses(
        (status = 200, description = "更新后的自定义字段", body = crate::api::response::ApiResponse<SongCustomFieldsResponse>),
        (status = 400, description = "字段键名无效", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "歌曲不存在", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn set_song_custom_fields_api(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
    Json(payload): Json<SetSongCustomFieldsRequest>,
) -> Result<Json<ApiResponse<SongCustomFieldsResponse>>, ApiError> {
    let items = set_song_custom_fields(&state.settings, song_id, &payload.fields)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(SongCustomFieldsResponse {
        song_id,
        items,
    })))
}

/// 列出曲库已发现的自定义字段键及高频示例值（供可视化条件构造器动态发现与联想）。
#[utoipa::path(
    get,
    path = "/api/library/custom-fields/keys",
    responses(
        (status = 200, description = "自定义字段键汇总", body = crate::api::response::ApiResponse<CustomFieldKeysResponse>)
    )
)]
pub async fn list_library_custom_field_keys(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<CustomFieldKeysResponse>>, ApiError> {
    let items = list_custom_field_keys(&state.settings)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(CustomFieldKeysResponse { items })))
}

/// 将单首曲目在 SQLite 中的全部标准扩展字段、自定义标签与自定义 KV 字段原子嵌入音频文件本体。
#[utoipa::path(
    post,
    path = "/api/library/songs/{id}/embed-all",
    params(("id" = i64, Path, description = "歌曲 ID")),
    responses(
        (status = 200, description = "原子嵌入完成", body = crate::api::response::ApiResponse<EmbedSongAllResult>),
        (status = 403, description = "曲库受只读保护禁止修改音频文件", body = crate::api::response::ApiResponse<serde_json::Value>),
        (status = 404, description = "歌曲不存在", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn embed_song_all_api(
    State(state): State<AppState>,
    Path(song_id): Path<i64>,
) -> Result<Json<ApiResponse<EmbedSongAllResult>>, ApiError> {
    let res = embed_song_all_to_audio(&state.settings, song_id)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(res)))
}

/// 增强 SmartQuery 检索：返回聚合统计（总数、预计总时长、平均 BPM）、全量命中 ID 与分页富曲目。
#[utoipa::path(
    get,
    path = "/api/library/query",
    params(EnrichedLibraryQuery),
    responses(
        (status = 200, description = "增强检索结果", body = crate::api::response::ApiResponse<EnrichedSongQueryResponse>),
        (status = 400, description = "查询语法无效", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn query_library_enriched(
    State(state): State<AppState>,
    Query(query): Query<EnrichedLibraryQuery>,
) -> Result<Json<ApiResponse<EnrichedSongQueryResponse>>, ApiError> {
    let raw = query.query.as_deref().unwrap_or("");
    let sort_by = query.sort_by.unwrap_or_default();
    let sort_order = query.sort_order.unwrap_or(match sort_by {
        TrackSortBy::AddedAt | TrackSortBy::FileMtime | TrackSortBy::Rating | TrackSortBy::Bpm => {
            SortOrder::Desc
        }
        _ => SortOrder::Asc,
    });
    let limit = query.limit.unwrap_or(60).clamp(1, 500);
    let offset = query.offset.unwrap_or(0);
    let report = query_songs_enriched(&state.settings, raw, sort_by, sort_order, limit, offset)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(report)))
}

/// 按 SmartQuery 或歌曲 ID 列表批量预览/修改标准字段、自定义标签与自定义 KV 字段（支持 `--embed` 原子写回）。
#[utoipa::path(
    post,
    path = "/api/library/modify",
    request_body = ModifySongsRequest,
    responses(
        (status = 200, description = "批量修改预览或执行结果", body = crate::api::response::ApiResponse<ModifySongsResponse>),
        (status = 400, description = "参数或字段名无效", body = crate::api::response::ApiResponse<serde_json::Value>)
    )
)]
pub async fn modify_library_songs_api(
    State(state): State<AppState>,
    Json(payload): Json<ModifySongsRequest>,
) -> Result<Json<ApiResponse<ModifySongsResponse>>, ApiError> {
    let res = modify_library_songs(&state.settings, &payload)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ApiResponse::ok(res)))
}
