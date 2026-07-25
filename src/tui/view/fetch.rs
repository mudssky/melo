//! TUI 视图侧的 HTTP 拉取助手（不改动 cli ApiClient）。

use serde::de::DeserializeOwned;

use crate::api::library::{
    LibraryAlbumItem, LibraryArtistItem, LibrarySongPage, LibrarySongSummary,
};
use crate::api::response::ApiResponse;
use crate::core::error::{MeloError, MeloResult};
use crate::tui::view::SongRow;

/// 默认分页大小。
pub const DEFAULT_PAGE_LIMIT: u32 = 50;

/// GET 并解包 `ApiResponse`。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
/// - `path_and_query`：以 `/` 开头的路径（可含 query）
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
pub async fn get_json<T>(base_url: &str, path_and_query: &str) -> MeloResult<T>
where
    T: DeserializeOwned,
{
    let url = format!("{}{}", base_url.trim_end_matches('/'), path_and_query);
    let response = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    decode_envelope(response).await
}

/// POST JSON 并解包 `ApiResponse`。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
/// - `path`：API 路径
/// - `body`：JSON 请求体
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
pub async fn post_json<T>(base_url: &str, path: &str, body: serde_json::Value) -> MeloResult<T>
where
    T: DeserializeOwned,
{
    let url = format!("{}{}", base_url.trim_end_matches('/'), path);
    let response = reqwest::Client::new()
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    decode_envelope(response).await
}

/// 解包统一响应壳。
///
/// # 参数
/// - `response`：HTTP 响应
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
async fn decode_envelope<T>(response: reqwest::Response) -> MeloResult<T>
where
    T: DeserializeOwned,
{
    let status = response.status();
    let envelope: ApiResponse<T> = response
        .json()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if envelope.code != 0 {
        return Err(MeloError::Message(format!(
            "api_error:{}:{}",
            envelope.code, envelope.msg
        )));
    }
    envelope.data.ok_or_else(|| {
        MeloError::Message(format!("api_error:missing_data:status={}", status.as_u16()))
    })
}

/// 拉取歌曲分页。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
/// - `limit`：页大小
/// - `offset`：偏移
///
/// # 返回值
/// - `MeloResult<LibrarySongPage>`：歌曲分页
pub async fn fetch_songs(base_url: &str, limit: u32, offset: u32) -> MeloResult<LibrarySongPage> {
    get_json(
        base_url,
        &format!("/api/library/songs?limit={limit}&offset={offset}"),
    )
    .await
}

/// 搜索歌曲。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
/// - `query`：SmartQuery 文本
/// - `limit`：页大小
/// - `offset`：偏移
///
/// # 返回值
/// - `MeloResult<LibrarySongPage>`：搜索结果
pub async fn fetch_search(
    base_url: &str,
    query: &str,
    limit: u32,
    offset: u32,
) -> MeloResult<LibrarySongPage> {
    let mut url = reqwest::Url::parse(&format!(
        "{}/api/library/search",
        base_url.trim_end_matches('/')
    ))
    .map_err(|err| MeloError::Message(err.to_string()))?;
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("limit", &limit.to_string())
        .append_pair("offset", &offset.to_string());
    let response = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    decode_envelope(response).await
}

/// 拉取艺术家列表。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
///
/// # 返回值
/// - `MeloResult<Vec<LibraryArtistItem>>`：艺术家列表
pub async fn fetch_artists(base_url: &str) -> MeloResult<Vec<LibraryArtistItem>> {
    get_json(base_url, "/api/library/artists").await
}

/// 拉取专辑列表。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
///
/// # 返回值
/// - `MeloResult<Vec<LibraryAlbumItem>>`：专辑列表
pub async fn fetch_albums(base_url: &str) -> MeloResult<Vec<LibraryAlbumItem>> {
    get_json(base_url, "/api/library/albums").await
}

/// 拉取脱敏配置。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
///
/// # 返回值
/// - `MeloResult<serde_json::Value>`：配置 JSON
pub async fn fetch_config(base_url: &str) -> MeloResult<serde_json::Value> {
    get_json(base_url, "/api/system/config").await
}

/// 将歌曲摘要转为视图行。
///
/// # 参数
/// - `items`：API 歌曲摘要
///
/// # 返回值
/// - `Vec<SongRow>`：视图行
pub fn song_rows(items: impl IntoIterator<Item = LibrarySongSummary>) -> Vec<SongRow> {
    items
        .into_iter()
        .map(|song| SongRow {
            id: song.id,
            title: song.title,
        })
        .collect()
}

/// 将配置 JSON 展平为只读行。
///
/// # 参数
/// - `value`：配置 JSON
///
/// # 返回值
/// - `Vec<String>`：`path = value` 行
pub fn flatten_config_lines(value: &serde_json::Value) -> Vec<String> {
    let mut lines = Vec::new();
    flatten_value("", value, &mut lines);
    lines
}

/// 递归展平 JSON。
///
/// # 参数
/// - `prefix`：当前路径前缀
/// - `value`：当前节点
/// - `out`：输出行缓冲
///
/// # 返回值
/// - 无
fn flatten_value(prefix: &str, value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                let next = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_value(&next, child, out);
            }
        }
        serde_json::Value::Array(items) => {
            out.push(format!("{prefix} = [{len} items]", len = items.len()));
        }
        other => {
            out.push(format!("{prefix} = {other}"));
        }
    }
}

/// 将选中歌曲加入队列。
///
/// # 参数
/// - `base_url`：daemon 基础 URL
/// - `song_id`：歌曲 ID
/// - `title`：展示标题
///
/// # 返回值
/// - `MeloResult<crate::core::model::player::PlayerSnapshot>`：最新播放快照
pub async fn queue_add_song(
    base_url: &str,
    song_id: i64,
    title: &str,
) -> MeloResult<crate::core::model::player::PlayerSnapshot> {
    // queue/add 需要 path；先查歌曲详情拿 path。
    let detail: crate::api::library::LibrarySongDetail =
        get_json(base_url, &format!("/api/library/songs/{song_id}")).await?;
    post_json(
        base_url,
        "/api/queue/add",
        serde_json::json!({
            "items": [{
                "song_id": song_id,
                "path": detail.path,
                "title": title,
                "duration_seconds": detail.duration_seconds,
            }]
        }),
    )
    .await
}
