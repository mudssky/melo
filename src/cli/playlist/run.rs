use serde::de::DeserializeOwned;

use crate::api::playlist::{
    PlaylistCreateRequest, PlaylistDetailResponse, PlaylistLoadResponse, PlaylistMutationResponse,
    PlaylistPreviewResponse, PlaylistSongsRequest, PlaylistSummaryResponse, PlaylistSyncResponse,
};
use crate::api::response::ApiResponse;
use crate::cli::args::PlaylistCommand;
use crate::cli::client::ApiClient;
use crate::core::error::{MeloError, MeloResult};

/// 执行 playlist 子命令。
///
/// # 参数
/// - `command`：playlist 子命令
/// - `client`：daemon 客户端；promote/cleanup 可不依赖
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn run_playlist_command(
    command: PlaylistCommand,
    client: Option<&ApiClient>,
) -> MeloResult<()> {
    match command {
        PlaylistCommand::List => {
            let client = require_client(client)?;
            let response: Vec<PlaylistSummaryResponse> = get_json(client, "/api/playlists").await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Show { name } => {
            let client = require_client(client)?;
            let response: PlaylistDetailResponse =
                get_json(client, &format!("/api/playlists/{}", encode_path(&name))).await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Create { name, desc } => {
            let client = require_client(client)?;
            let response: PlaylistMutationResponse = post_json(
                client,
                "/api/playlists",
                &PlaylistCreateRequest {
                    name,
                    description: desc,
                },
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Delete { name } => {
            let client = require_client(client)?;
            let response: PlaylistMutationResponse =
                delete_json(client, &format!("/api/playlists/{}", encode_path(&name))).await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Rename { old, new } => {
            let client = require_client(client)?;
            let response: PlaylistMutationResponse = post_json(
                client,
                &format!("/api/playlists/{}/rename", encode_path(&old)),
                &serde_json::json!({ "name": new }),
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Add { name, song_ids } => {
            if song_ids.is_empty() {
                return Err(MeloError::Message(
                    "playlist add requires at least one song id".to_string(),
                ));
            }
            let client = require_client(client)?;
            let response: PlaylistMutationResponse = post_json(
                client,
                &format!("/api/playlists/{}/add", encode_path(&name)),
                &PlaylistSongsRequest { song_ids },
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Remove { name, song_ids } => {
            if song_ids.is_empty() {
                return Err(MeloError::Message(
                    "playlist remove requires at least one song id".to_string(),
                ));
            }
            let client = require_client(client)?;
            let response: PlaylistMutationResponse = post_json(
                client,
                &format!("/api/playlists/{}/remove", encode_path(&name)),
                &PlaylistSongsRequest { song_ids },
            )
            .await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Load {
            name,
            append,
            replace: _,
            play,
        } => {
            let client = require_client(client)?;
            // 默认 replace；仅 --append 时追加。
            let mode = if append { "append" } else { "replace" };
            let mut path = format!("/api/playlists/{}/load?mode={mode}", encode_path(&name));
            if play {
                path.push_str("&play=true");
            }
            let response: PlaylistLoadResponse =
                post_json(client, &path, &serde_json::json!({})).await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Preview { name } => {
            let client = require_client(client)?;
            let mut url =
                reqwest::Url::parse(&format!("{}/api/playlists/preview", client.base_url()))
                    .map_err(|err| MeloError::Message(err.to_string()))?;
            url.query_pairs_mut().append_pair("name", &name);
            let response: PlaylistPreviewResponse = get_url(url.as_str()).await?;
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
        }
        PlaylistCommand::Sync { name } => {
            let client = require_client(client)?;
            let mut path = "/api/playlists/sync".to_string();
            if let Some(name) = name.as_ref() {
                path.push_str(&format!("?name={}", urlencoding_simple(name)));
            }
            let response: PlaylistSyncResponse =
                post_json(client, &path, &serde_json::json!({})).await?;
            // 一期明确提示 smart sync 为 no-op。
            println!("{}", serde_json::to_string_pretty(&response).unwrap());
            if response.noop {
                eprintln!("note: smart playlist sync is a no-op in phase 1 (config-driven)");
            }
        }
        PlaylistCommand::Promote {
            source_key,
            new_name,
        } => {
            let settings = crate::core::config::settings::Settings::load()?;
            crate::domain::playlist::service::PlaylistService::new(settings)
                .promote_ephemeral(&source_key, &new_name)
                .await?;
            println!("{new_name}");
        }
        PlaylistCommand::Cleanup { expired } => {
            if expired {
                let settings = crate::core::config::settings::Settings::load()?;
                let deleted = crate::domain::playlist::service::PlaylistService::new(settings)
                    .cleanup_expired(&crate::core::db::now_text())
                    .await?;
                println!("{deleted}");
            } else {
                println!("0");
            }
        }
    }

    Ok(())
}

/// 要求存在 daemon 客户端。
///
/// # 参数
/// - `client`：可选客户端
///
/// # 返回值
/// - `MeloResult<&ApiClient>`：可用客户端
fn require_client(client: Option<&ApiClient>) -> MeloResult<&ApiClient> {
    client.ok_or_else(|| MeloError::Message("daemon_client_required".to_string()))
}

/// URL 路径段编码（保留 `/` 以外字符的安全转义）。
///
/// # 参数
/// - `value`：原始路径段
///
/// # 返回值
/// - `String`：编码后文本
fn encode_path(value: &str) -> String {
    urlencoding_simple(value)
}

/// 轻量 URL 编码，避免额外依赖。
///
/// # 参数
/// - `value`：原始文本
///
/// # 返回值
/// - `String`：编码结果
fn urlencoding_simple(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{byte:02X}"));
            }
        }
    }
    out
}

/// GET 相对路径并解包 `ApiResponse`。
///
/// # 参数
/// - `client`：HTTP 客户端
/// - `path`：API 路径
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
async fn get_json<T>(client: &ApiClient, path: &str) -> MeloResult<T>
where
    T: DeserializeOwned,
{
    get_url(&format!("{}{path}", client.base_url())).await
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
/// - `body`：请求体
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
async fn post_json<T, B>(client: &ApiClient, path: &str, body: &B) -> MeloResult<T>
where
    T: DeserializeOwned,
    B: serde::Serialize,
{
    decode_envelope(
        reqwest::Client::new()
            .post(format!("{}{path}", client.base_url()))
            .json(body)
            .send()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?,
    )
    .await
}

/// DELETE 并解包 `ApiResponse`。
///
/// # 参数
/// - `client`：HTTP 客户端
/// - `path`：API 路径
///
/// # 返回值
/// - `MeloResult<T>`：业务数据
async fn delete_json<T>(client: &ApiClient, path: &str) -> MeloResult<T>
where
    T: DeserializeOwned,
{
    decode_envelope(
        reqwest::Client::new()
            .delete(format!("{}{path}", client.base_url()))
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
