use serde::de::DeserializeOwned;

use crate::api::library::{
    LibraryOrganizeApplyResponse, LibraryOrganizePreviewResponse, LibraryOrganizeRequest,
    LibraryScanRequest, LibraryScanResponse, LibrarySongDetail, LibrarySongPage,
    LibraryStatsResponse,
};
use crate::cli::args::LibraryCommand;
use crate::cli::client::ApiClient;
use crate::cli::output::emit_success;
use crate::core::error::{MeloError, MeloResult};

/// 执行 library 子命令，统一经 daemon HTTP 面落地。
///
/// # 参数
/// - `command`：library 子命令
/// - `client`：已发现 / 已拉起的 daemon 客户端
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn run_library_command(command: LibraryCommand, client: &ApiClient) -> MeloResult<()> {
    match command {
        LibraryCommand::Scan { path } => {
            let response: LibraryScanResponse =
                post_json(client, "/api/library/scan", &LibraryScanRequest { path }).await?;
            emit_success(&response)?;
        }
        LibraryCommand::List { limit, offset } => {
            let mut path = "/api/library/songs".to_string();
            append_page_query(&mut path, limit, offset);
            let response: LibrarySongPage = get_json(client, &path).await?;
            emit_success(&response)?;
        }
        LibraryCommand::Search { query } => {
            let mut url = reqwest::Url::parse(&format!("{}/api/library/search", client.base_url()))
                .map_err(|err| MeloError::Message(err.to_string()))?;
            url.query_pairs_mut().append_pair("query", &query);
            let response: LibrarySongPage = get_url(url.as_str()).await?;
            emit_success(&response)?;
        }
        LibraryCommand::Show { id } => {
            let response: LibrarySongDetail =
                get_json(client, &format!("/api/library/songs/{id}")).await?;
            emit_success(&response)?;
        }
        LibraryCommand::Stats => {
            let response: LibraryStatsResponse = get_json(client, "/api/library/stats").await?;
            emit_success(&response)?;
        }
        LibraryCommand::Organize {
            preview,
            apply,
            yes,
            song,
            rule,
        } => {
            let body = LibraryOrganizeRequest {
                song_id: song,
                rule,
            };
            // 默认 preview；仅 --apply 时执行落盘，且必须 --yes。
            if apply && !preview {
                if !yes {
                    return Err(MeloError::Message(
                        "organize_apply_requires_yes: run --preview first, then --apply --yes"
                            .to_string(),
                    ));
                }
                let response: LibraryOrganizeApplyResponse =
                    post_json(client, "/api/library/organize/apply", &body).await?;
                emit_success(&response)?;
                eprintln!(
                    "note: organize applied={} skipped={} failed={}",
                    response.applied,
                    response.skipped,
                    response.failed.len()
                );
                for fail in &response.failed {
                    eprintln!(
                        "note: failed song_id={} error={} source={}",
                        fail.song_id, fail.error, fail.source_path
                    );
                }
            } else {
                let response: LibraryOrganizePreviewResponse =
                    post_json(client, "/api/library/organize/preview", &body).await?;
                emit_success(&response)?;
                eprintln!(
                    "note: organize preview total={} movable={} conflicts={} skipped={} (apply needs --apply --yes)",
                    response.summary.total,
                    response.summary.movable,
                    response.summary.conflicts,
                    response.summary.skipped
                );
            }
        }
    }

    Ok(())
}

/// 向 path 追加分页 query。
///
/// # 参数
/// - `path`：可变路径缓冲
/// - `limit`：可选 limit
/// - `offset`：可选 offset
///
/// # 返回值
/// - 无
fn append_page_query(path: &mut String, limit: Option<u32>, offset: Option<u32>) {
    let mut pairs = Vec::new();
    if let Some(limit) = limit {
        pairs.push(format!("limit={limit}"));
    }
    if let Some(offset) = offset {
        pairs.push(format!("offset={offset}"));
    }
    if !pairs.is_empty() {
        path.push('?');
        path.push_str(&pairs.join("&"));
    }
}

/// GET 相对路径并解包 `ApiResponse`。
///
/// # 参数
/// - `client`：HTTP 客户端
/// - `path`：以 `/` 开头的 API 路径
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
async fn get_json<T>(client: &ApiClient, path: &str) -> MeloResult<T>
where
    T: DeserializeOwned,
{
    let url = format!("{}{}", client.base_url(), path);
    get_url(&url).await
}

/// GET 完整 URL 并解包 `ApiResponse`。
///
/// # 参数
/// - `url`：完整 URL
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
async fn get_url<T>(url: &str) -> MeloResult<T>
where
    T: DeserializeOwned,
{
    decode_envelope(
        reqwest::Client::new()
            .get(url)
            .send()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?,
    )
    .await
}

/// POST JSON 并解包 `ApiResponse`。
///
/// # 参数
/// - `client`：HTTP 客户端
/// - `path`：API 路径
/// - `body`：可序列化请求体
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
async fn post_json<T, B>(client: &ApiClient, path: &str, body: &B) -> MeloResult<T>
where
    T: DeserializeOwned,
    B: serde::Serialize,
{
    let url = format!("{}{}", client.base_url(), path);
    decode_envelope(
        reqwest::Client::new()
            .post(url)
            .json(body)
            .send()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?,
    )
    .await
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
    ApiClient::decode_api_response(response).await
}
