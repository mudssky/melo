use crate::api::library::{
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
            let response: LibraryScanResponse = client
                .post_json_data(
                    "/api/library/scan",
                    serde_json::json!(LibraryScanRequest { path }),
                )
                .await?;
            emit_success(&response)?;
        }
        LibraryCommand::List { limit, offset } => {
            let mut path = "/api/library/songs".to_string();
            append_page_query(&mut path, limit, offset);
            let response: LibrarySongPage = client.get_json(&path).await?;
            emit_success(&response)?;
        }
        LibraryCommand::Search { query } => {
            let mut url = reqwest::Url::parse(&format!("{}/api/library/search", client.base_url()))
                .map_err(|err| MeloError::Message(err.to_string()))?;
            url.query_pairs_mut().append_pair("query", &query);
            let response: LibrarySongPage = client
                .get_json(&format!(
                    "/api/library/search?{}",
                    url.query().unwrap_or_default()
                ))
                .await?;
            emit_success(&response)?;
        }
        LibraryCommand::Show { id } => {
            let response: LibrarySongDetail =
                client.get_json(&format!("/api/library/songs/{id}")).await?;
            emit_success(&response)?;
        }
        LibraryCommand::Stats => {
            let response: LibraryStatsResponse = client.get_json("/api/library/stats").await?;
            emit_success(&response)?;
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
