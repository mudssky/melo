use crate::cli::client::ApiClient;
use crate::cli::output::daemon_unavailable_error;
use crate::core::error::{MeloError, MeloResult};

/// 只读命令观察到的 daemon 状态。
pub enum ObservedDaemon {
    /// daemon 可用，可继续发起只读请求。
    Running {
        client: ApiClient,
        base_url: String,
        docs_url: String,
        openapi_url: String,
    },
    /// daemon 不可用，应给出友好提示。
    Unavailable { reason: String, hint: String },
}

/// 观察只读命令所依赖的 daemon 是否可用。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<ObservedDaemon>`：观察结果
pub async fn observe_read_only_daemon() -> MeloResult<ObservedDaemon> {
    let (raw_base_url, token) = if let Ok(base_url) = std::env::var("MELO_BASE_URL") {
        let trimmed = base_url.trim().to_string();
        if trimmed.is_empty() {
            return Ok(unavailable_daemon());
        }
        let token = crate::cli::client::api_token_from_env()
            .or_else(|| crate::daemon::registry::resolve_registered_token_for_base_url(&trimmed));
        (trimmed, token)
    } else if let Some(registration) = crate::daemon::registry::load_registration().await? {
        let token = crate::cli::client::api_token_from_env().or(registration.api_token);
        (registration.base_url, token)
    } else {
        return Ok(unavailable_daemon());
    };

    // 探活阶段使用 500ms 短超时客户端，避免挂死的监听端口卡死 CLI；
    // 探活通过后必须切换为常规无短超时客户端，避免大曲库回填/统计等只读重请求被 500ms 误杀。
    let probe_client = ApiClient::new_probe_with_token(raw_base_url.clone(), token.clone());
    if probe_client.health().await.is_err() {
        return Ok(unavailable_daemon());
    }

    let base_url = raw_base_url.trim_end_matches('/').to_string();
    let client = ApiClient::new_with_token(base_url.clone(), token);
    Ok(ObservedDaemon::Running {
        docs_url: format!("{base_url}/api/docs/"),
        openapi_url: format!("{base_url}/api/openapi.json"),
        client,
        base_url,
    })
}

/// 返回 daemon 不可用错误（由 main 统一 emit envelope + exit 3）。
///
/// # 参数
/// - `reason`：失败原因
/// - `hint`：下一步提示
///
/// # 返回值
/// - `MeloError`：统一错误对象
pub fn print_unavailable_and_error(reason: &str, hint: &str) -> MeloError {
    daemon_unavailable_error(reason, hint)
}

/// 生成统一的 daemon 不可用结果。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `ObservedDaemon`：不可用状态
fn unavailable_daemon() -> ObservedDaemon {
    ObservedDaemon::Unavailable {
        reason: "daemon is unavailable".to_string(),
        hint: "run `melo daemon start`".to_string(),
    }
}

#[cfg(test)]
mod tests;
