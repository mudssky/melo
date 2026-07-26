use axum::http::HeaderMap;

use crate::api::error::ApiError;

/// 播放域：全局服务器出声 vs 客户端私人队列。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackScope {
    /// 全局 `PlayerService` 域（remote / legacy）。
    Server,
    /// 带 `X-Melo-Client-Id` 的客户端域（local）。
    Client(String),
}

const HEADER_CLIENT_ID: &str = "x-melo-client-id";
const HEADER_PLAYBACK_TARGET: &str = "x-melo-playback-target";
const MAX_CLIENT_ID_LEN: usize = 128;

/// 从请求头解析播放域。
///
/// 规则：
/// - `X-Melo-Playback-Target: server` → Server（即使有 client_id）
/// - `X-Melo-Playback-Target: client` → 需要合法 client_id
/// - 无 target 但有 client_id → Client（多设备默认隔离）
/// - 无 target 且无 client_id → Server（兼容今日全局行为）
///
/// # 参数
/// - `headers`：HTTP 请求头
///
/// # 返回值
/// - `Result<PlaybackScope, ApiError>`：解析结果；非法 id 返回 400
pub fn resolve_playback_scope(headers: &HeaderMap) -> Result<PlaybackScope, ApiError> {
    let client_id = header_str(headers, HEADER_CLIENT_ID)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let target = header_str(headers, HEADER_PLAYBACK_TARGET)
        .map(str::trim)
        .map(|value| value.to_ascii_lowercase());

    match target.as_deref() {
        Some("server") => Ok(PlaybackScope::Server),
        Some("client") => {
            let id = client_id.ok_or_else(|| {
                ApiError::invalid_request("missing_x_melo_client_id_for_client_target")
            })?;
            Ok(PlaybackScope::Client(validate_client_id(id)?))
        }
        Some(other) => Err(ApiError::invalid_request(format!(
            "invalid_playback_target:{other}"
        ))),
        None => {
            if let Some(id) = client_id {
                Ok(PlaybackScope::Client(validate_client_id(id)?))
            } else {
                Ok(PlaybackScope::Server)
            }
        }
    }
}

/// 读取可选的 `X-Melo-Client-Id`（校验通过才返回）。
///
/// # 参数
/// - `headers`：HTTP 请求头
///
/// # 返回值
/// - `Result<Option<String>, ApiError>`：无头为 None；非法为 400
pub fn optional_client_id(headers: &HeaderMap) -> Result<Option<String>, ApiError> {
    match header_str(headers, HEADER_CLIENT_ID)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(id) => Ok(Some(validate_client_id(id)?)),
        None => Ok(None),
    }
}

/// 校验 client_id 长度与字符集（宽松 UUID/可打印标识）。
///
/// # 参数
/// - `client_id`：原始 ID
///
/// # 返回值
/// - `Result<String, ApiError>`：规范化后的 ID
fn validate_client_id(client_id: &str) -> Result<String, ApiError> {
    if client_id.len() > MAX_CLIENT_ID_LEN {
        return Err(ApiError::invalid_request("client_id_too_long"));
    }
    let valid = client_id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
    if !valid {
        return Err(ApiError::invalid_request("client_id_invalid_chars"));
    }
    Ok(client_id.to_string())
}

/// 读取首个 header 文本值。
///
/// # 参数
/// - `headers`：请求头
/// - `name`：header 名
///
/// # 返回值
/// - `Option<&str>`：文本值
fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

#[cfg(test)]
mod tests;
