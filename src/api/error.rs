use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::api::response::ApiResponse;
use crate::core::error::MeloError;
use crate::domain::player::output_lock::{OutputHolder, OutputLockError};

/// HTTP API 统一错误。
#[derive(Debug, Clone)]
pub struct ApiError {
    /// 对应的 HTTP 状态码。
    pub status: StatusCode,
    /// 稳定业务错误码。
    pub code: i32,
    /// 对调用方稳定的错误消息。
    pub msg: String,
    /// 可选附加数据（如 output lock holder）。
    pub data: Option<serde_json::Value>,
}

impl ApiError {
    /// 创建请求无效错误。
    ///
    /// # 参数
    /// - `msg`：错误消息
    ///
    /// # 返回值
    /// - `Self`：API 错误
    pub fn invalid_request(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: 1001,
            msg: msg.into(),
            data: None,
        }
    }

    /// 创建目标类型不支持错误。
    ///
    /// # 参数
    /// - `msg`：错误消息
    ///
    /// # 返回值
    /// - `Self`：API 错误
    pub fn unsupported_target(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: 1302,
            msg: msg.into(),
            data: None,
        }
    }

    /// 创建资源不存在错误（HTTP 404 / code=1404）。
    ///
    /// # 参数
    /// - `msg`：稳定错误消息
    ///
    /// # 返回值
    /// - `Self`：404 API 错误
    pub(crate) fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: 1404,
            msg: msg.into(),
            data: None,
        }
    }

    /// 创建内部错误。
    ///
    /// # 参数
    /// - `msg`：错误消息
    ///
    /// # 返回值
    /// - `Self`：API 错误
    pub fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: 1599,
            msg: msg.into(),
            data: None,
        }
    }

    /// 创建未授权错误（HTTP 401 / code=1401）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：统一 unauthorized envelope，不回显期望 token
    pub fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: 1401,
            msg: "unauthorized".to_string(),
            data: None,
        }
    }

    /// 创建已认证但无权限错误（HTTP 403 / code=1403）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：统一 forbidden envelope
    pub fn forbidden() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: 1403,
            msg: "forbidden".to_string(),
            data: None,
        }
    }

    /// 客户端域不允许服务器出声控制（HTTP 409 / code=1409）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：稳定 envelope
    pub fn client_scope_no_server_output() -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: 1409,
            msg: "client_scope_no_server_output".to_string(),
            data: None,
        }
    }

    /// 服务器出声锁被他人持有或未持有（HTTP 409 / code=1423）。
    ///
    /// # 参数
    /// - `holder`：可选持有者
    /// - `expires_in_ms`：可选剩余租约
    ///
    /// # 返回值
    /// - `Self`：含 holder 短信息的 envelope
    pub fn output_lock_held(holder: Option<&OutputHolder>, expires_in_ms: Option<u64>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: 1423,
            msg: "output_lock_held".to_string(),
            data: Some(serde_json::json!({
                "holder_client_id": holder.map(|h| h.client_id.clone()),
                "holder_name": holder.and_then(|h| h.name.clone()),
                "expires_in_ms": expires_in_ms,
            })),
        }
    }

    /// 禁止 steal（HTTP 403 / code=1424）。
    ///
    /// # 参数
    /// - `holder`：当前持有者
    /// - `expires_in_ms`：剩余租约
    ///
    /// # 返回值
    /// - `Self`：稳定 envelope
    pub fn output_steal_forbidden(holder: &OutputHolder, expires_in_ms: u64) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: 1424,
            msg: "output_steal_forbidden".to_string(),
            data: Some(serde_json::json!({
                "holder_client_id": holder.client_id,
                "holder_name": holder.name,
                "expires_in_ms": expires_in_ms,
            })),
        }
    }
}

impl From<MeloError> for ApiError {
    fn from(value: MeloError) -> Self {
        match value {
            MeloError::Message(message) if message == "unsupported_open_format" => {
                Self::unsupported_target(message)
            }
            MeloError::Message(message) if message == "open_target_empty" => Self {
                status: StatusCode::CONFLICT,
                code: 1201,
                msg: message,
                data: None,
            },
            MeloError::Message(message) if message == "queue index out of range" => Self {
                status: StatusCode::BAD_REQUEST,
                code: 1102,
                msg: "invalid_queue_index".to_string(),
                data: None,
            },
            MeloError::Message(message) if message == "queue is empty" => Self {
                status: StatusCode::CONFLICT,
                code: 1201,
                msg: "queue_empty".to_string(),
                data: None,
            },
            MeloError::Message(message) if message == "queue has no next item" => Self {
                status: StatusCode::CONFLICT,
                code: 1202,
                msg: "queue_no_next".to_string(),
                data: None,
            },
            MeloError::Message(message) if message == "queue has no previous item" => Self {
                status: StatusCode::CONFLICT,
                code: 1202,
                msg: "queue_no_prev".to_string(),
                data: None,
            },
            err @ (MeloError::SongNotFound(_) | MeloError::AudioFileMissing) => {
                Self::not_found(err.to_string())
            }
            MeloError::Message(message)
                if message.starts_with("library_root_not_found:")
                    || message.starts_with("tag_not_found:") =>
            {
                Self::not_found(message)
            }
            MeloError::LibraryReadOnly => Self {
                status: StatusCode::FORBIDDEN,
                code: 1403,
                msg: value.to_string(),
                data: None,
            },
            MeloError::Message(message)
                if message == "scan_cancelled"
                    || message == "library_scan_already_running"
                    || message == "audio_changed_during_write"
                    || message == "organize_plan_stale"
                    || message == "tag_conflict" =>
            {
                Self {
                    status: StatusCode::CONFLICT,
                    code: 1409,
                    msg: message,
                    data: None,
                }
            }
            MeloError::Message(message)
                if message.starts_with("invalid_template:")
                    || message == "invalid_tag_name"
                    || message == "cannot_merge_same_tag"
                    || message.starts_with("invalid_custom_field_key:")
                    || message.starts_with("invalid_modify_field:")
                    || message.starts_with("invalid_modify_request:") =>
            {
                Self::invalid_request(message)
            }
            MeloError::Message(message) => Self::internal(message),
        }
    }
}

impl From<OutputLockError> for ApiError {
    fn from(value: OutputLockError) -> Self {
        match value {
            OutputLockError::HeldByOther {
                holder,
                expires_in_ms,
            }
            | OutputLockError::NotController {
                holder: Some(holder),
                expires_in_ms: Some(expires_in_ms),
            } => Self::output_lock_held(Some(&holder), Some(expires_in_ms)),
            OutputLockError::NotController {
                holder,
                expires_in_ms,
            } => Self::output_lock_held(holder.as_ref(), expires_in_ms),
            OutputLockError::StealForbidden {
                holder,
                expires_in_ms,
            } => Self::output_steal_forbidden(&holder, expires_in_ms),
            OutputLockError::NotHolder => Self {
                status: StatusCode::CONFLICT,
                code: 1423,
                msg: "output_lock_not_holder".to_string(),
                data: None,
            },
            OutputLockError::Poisoned => Self::internal("output_lock_poisoned"),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ApiResponse::<serde_json::Value> {
                code: self.code,
                msg: self.msg,
                data: self.data,
            }),
        )
            .into_response()
    }
}
