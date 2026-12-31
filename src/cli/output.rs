use std::cell::Cell;
use std::io::{self, Write};

use serde::Serialize;
use serde_json::Value;

use crate::core::error::MeloError;

/// CLI 机器可读输出格式。
///
/// 默认 `Pretty`：与历史 `serde_json::to_string_pretty` 行为兼容，降低脚本破坏面。
/// Agent 侧显式传 `--format json` / `--json` 获取 compact JSON。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    /// compact JSON（Agent / 脚本首选）
    Json,
    /// pretty JSON（默认，兼容现有人工阅读与旧断言）
    #[default]
    Pretty,
    /// 保留少量 daemon 人话路径；业务成功仍优先 JSON 友好
    Human,
}

/// 失败 envelope 的稳定 `code` 字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    DaemonUnavailable,
    ApiError,
    Usage,
    Transport,
    Internal,
}

impl ErrorCode {
    /// 返回 envelope 中的稳定字符串码。
    ///
    /// # 参数
    /// - `self`：错误码
    ///
    /// # 返回值
    /// - `&'static str`：契约字符串
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DaemonUnavailable => "daemon_unavailable",
            Self::ApiError => "api_error",
            Self::Usage => "usage",
            Self::Transport => "transport",
            Self::Internal => "internal",
        }
    }

    /// 映射进程退出码。
    ///
    /// # 参数
    /// - `self`：错误码
    ///
    /// # 返回值
    /// - `i32`：0/1/2/3/4 契约退出码
    pub fn exit_code(self) -> i32 {
        match self {
            Self::DaemonUnavailable => 3,
            Self::Usage => 2,
            Self::Transport => 4,
            Self::ApiError | Self::Internal => 1,
        }
    }
}

/// 统一失败输出体。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ErrorEnvelope {
    /// 恒为 false，便于 Agent 一眼判定。
    pub ok: bool,
    /// 稳定错误类别。
    pub code: String,
    /// API / 业务数字码；非 api_error 时为 0。
    pub api_code: i64,
    /// 人类可读主消息。
    pub message: String,
    /// 下一步提示（可为空串）。
    pub hint: String,
}

impl ErrorEnvelope {
    /// 构造失败 envelope。
    ///
    /// # 参数
    /// - `code`：错误类别
    /// - `api_code`：API 数字码
    /// - `message`：主消息
    /// - `hint`：提示
    ///
    /// # 返回值
    /// - `Self`：可序列化 envelope
    pub fn new(
        code: ErrorCode,
        api_code: i64,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            ok: false,
            code: code.as_str().to_string(),
            api_code,
            message: message.into(),
            hint: hint.into(),
        }
    }
}

thread_local! {
    /// 当前命令的输出格式；由 `run_prepared` 在入口设置。
    static CURRENT_FORMAT: Cell<OutputFormat> = const { Cell::new(OutputFormat::Pretty) };
}

/// 设置当前进程线程的输出格式。
///
/// # 参数
/// - `format`：输出格式
///
/// # 返回值
/// - 无
pub fn set_format(format: OutputFormat) {
    CURRENT_FORMAT.with(|cell| cell.set(format));
}

/// 读取当前输出格式。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `OutputFormat`：当前格式
pub fn current_format() -> OutputFormat {
    CURRENT_FORMAT.with(|cell| cell.get())
}

/// 解析 `--format` 取值。
///
/// # 参数
/// - `value`：原始字符串
///
/// # 返回值
/// - `Result<OutputFormat, MeloError>`：解析结果；非法值返回 usage 错误
pub fn parse_format(value: &str) -> Result<OutputFormat, MeloError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "json" | "compact" | "compact-json" => Ok(OutputFormat::Json),
        "pretty" | "pretty-json" => Ok(OutputFormat::Pretty),
        "human" | "text" => Ok(OutputFormat::Human),
        other => Err(MeloError::Message(format!(
            "unsupported_output_format:{other}"
        ))),
    }
}

/// 将可序列化成功载荷写到 stdout。
///
/// - `Json` → 紧凑 JSON（Agent / 脚本首选）；
/// - `Pretty` → 缩进 JSON（非 TTY 默认，兼容既有脚本与集成测试）；
/// - `Human` → 通用缩进键值人类可读文本（自动换算字节、时长与耗时单位）。
///
/// # 参数
/// - `value`：成功载荷
///
/// # 返回值
/// - `Result<(), MeloError>`：序列化或 IO 失败
pub fn emit_success<T: Serialize>(value: &T) -> Result<(), MeloError> {
    let format = current_format();
    let text = match format {
        OutputFormat::Json => serde_json::to_string(value)
            .map_err(|err| MeloError::Message(format!("serialize_success_failed:{err}")))?,
        OutputFormat::Pretty => serde_json::to_string_pretty(value)
            .map_err(|err| MeloError::Message(format!("serialize_success_failed:{err}")))?,
        OutputFormat::Human => {
            let json_val = serde_json::to_value(value)
                .map_err(|err| MeloError::Message(format!("serialize_success_failed:{err}")))?;
            crate::cli::human::render_generic_human(&json_val)
        }
    };
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{text}")
        .map_err(|err| MeloError::Message(format!("write_stdout_failed:{err}")))?;
    Ok(())
}

/// 输出成功结果：在 `Human` 模式下调用专属终端排版渲染器，在 `Json`/`Pretty` 模式下输出原始 JSON。
///
/// # 参数
/// - `value`：可序列化的完整成功载荷
/// - `render_human`：仅在 `OutputFormat::Human` 下执行的人类可读渲染闭包
///
/// # 返回值
/// - `Result<(), MeloError>`：序列化或写出结果
pub fn emit_with_human<T: Serialize>(
    value: &T,
    render_human: impl FnOnce(&T) -> String,
) -> Result<(), MeloError> {
    if current_format() == OutputFormat::Human {
        let text = render_human(value);
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{text}")
            .map_err(|err| MeloError::Message(format!("write_stdout_failed:{err}")))?;
        return Ok(());
    }
    emit_success(value)
}

/// 将任意 JSON Value 作为成功输出（便于组装临时对象）。
///
/// # 参数
/// - `value`：JSON 值
///
/// # 返回值
/// - `Result<(), MeloError>`：写出结果
pub fn emit_success_value(value: &Value) -> Result<(), MeloError> {
    emit_success(value)
}

/// 分类 `MeloError` 为 envelope + 退出码。
///
/// # 参数
/// - `err`：原始错误
///
/// # 返回值
/// - `(ErrorEnvelope, i32)`：envelope 与进程退出码
pub fn classify_error(err: &MeloError) -> (ErrorEnvelope, i32) {
    let raw = err.to_string();
    let (code, api_code, message, hint) = classify_message(&raw);
    let envelope = ErrorEnvelope::new(code, api_code, message, hint);
    let exit = code.exit_code();
    (envelope, exit)
}

/// 打印失败 envelope（或 Human 纯文本）到 stderr，返回退出码。
///
/// # 参数
/// - `err`：原始错误
///
/// # 返回值
/// - `i32`：应交给 `process::exit` 的码
pub fn emit_error(err: &MeloError) -> i32 {
    let (envelope, exit) = classify_error(err);
    let _ = write_error_envelope(&envelope);
    exit
}

/// 直接按已构造 envelope 输出并返回退出码。
///
/// # 参数
/// - `code`：错误类别
/// - `api_code`：API 数字码
/// - `message`：主消息
/// - `hint`：提示
///
/// # 返回值
/// - `i32`：退出码
pub fn emit_error_parts(
    code: ErrorCode,
    api_code: i64,
    message: impl Into<String>,
    hint: impl Into<String>,
) -> i32 {
    let envelope = ErrorEnvelope::new(code, api_code, message, hint);
    let exit = code.exit_code();
    let _ = write_error_envelope(&envelope);
    exit
}

/// 构造 daemon 不可用错误（不直接打印；由 main 的 emit_error 统一输出）。
///
/// # 参数
/// - `reason`：失败原因
/// - `hint`：下一步提示
///
/// # 返回值
/// - `MeloError`：可被 classify 识别的结构化消息
pub fn daemon_unavailable_error(reason: &str, hint: &str) -> MeloError {
    // 使用 SOH 分隔，避免 reason/hint 中的冒号破坏解析。
    MeloError::Message(format!("daemon_unavailable\u{1}{reason}\u{1}{hint}"))
}

/// 写出失败 envelope。
///
/// # 参数
/// - `envelope`：失败体
///
/// # 返回值
/// - `io::Result<()>`：IO 结果
fn write_error_envelope(envelope: &ErrorEnvelope) -> io::Result<()> {
    let format = current_format();
    let mut stderr = io::stderr().lock();
    match format {
        OutputFormat::Human => {
            // Human：保留可扫读的两行，并附上稳定 code 方便脚本 grep。
            writeln!(stderr, "{}", envelope.message)?;
            if !envelope.hint.is_empty() {
                writeln!(stderr, "{}", envelope.hint)?;
            }
            if envelope.code == ErrorCode::DaemonUnavailable.as_str() {
                // 兼容旧测：确保出现 daemon / start 关键词（message/hint 已含）
            }
            Ok(())
        }
        OutputFormat::Json => {
            let text = serde_json::to_string(envelope).unwrap_or_else(|_| {
                r#"{"ok":false,"code":"internal","api_code":0,"message":"serialize_error","hint":""}"#
                    .to_string()
            });
            writeln!(stderr, "{text}")
        }
        OutputFormat::Pretty => {
            let text = serde_json::to_string_pretty(envelope).unwrap_or_else(|_| {
                r#"{
  "ok": false,
  "code": "internal",
  "api_code": 0,
  "message": "serialize_error",
  "hint": ""
}"#
                .to_string()
            });
            writeln!(stderr, "{text}")
        }
    }
}

/// 按消息文本分类错误。
///
/// # 参数
/// - `raw`：`MeloError` 显示文本
///
/// # 返回值
/// - `(ErrorCode, i64, String, String)`：类别、api_code、message、hint
fn classify_message(raw: &str) -> (ErrorCode, i64, String, String) {
    if let Some(rest) = raw.strip_prefix("daemon_unavailable\u{1}") {
        let mut parts = rest.splitn(2, '\u{1}');
        let reason = parts.next().unwrap_or("daemon is unavailable").to_string();
        let hint = parts
            .next()
            .unwrap_or("run `melo daemon start`")
            .to_string();
        return (ErrorCode::DaemonUnavailable, 0, reason, hint);
    }
    if raw == "daemon_unavailable" {
        return (
            ErrorCode::DaemonUnavailable,
            0,
            "daemon is unavailable".to_string(),
            "run `melo daemon start`".to_string(),
        );
    }
    if let Some(rest) = raw.strip_prefix("api_error:") {
        // api_error:{code}:{msg} 或 api_error:missing_data:...
        if let Some((code_text, msg)) = rest.split_once(':')
            && let Ok(api_code) = code_text.parse::<i64>()
        {
            return (
                ErrorCode::ApiError,
                api_code,
                msg.to_string(),
                String::new(),
            );
        }
        return (ErrorCode::ApiError, 0, rest.to_string(), String::new());
    }
    if is_usage_message(raw) {
        return (ErrorCode::Usage, 0, raw.to_string(), String::new());
    }
    if is_transport_message(raw) {
        return (ErrorCode::Transport, 0, raw.to_string(), String::new());
    }
    (ErrorCode::Internal, 0, raw.to_string(), String::new())
}

/// 判断是否为用法/参数类错误。
///
/// # 参数
/// - `raw`：错误文本
///
/// # 返回值
/// - `bool`：是否 usage
fn is_usage_message(raw: &str) -> bool {
    raw.starts_with("missing_")
        || raw.starts_with("unsupported_log_level:")
        || raw.starts_with("unsupported_output_format:")
        || raw.starts_with("unsupported_watch_event_kind:")
        || raw.contains("requires at least one")
        || raw.starts_with("only ")
        || raw.starts_with("SQL must not")
        || raw.starts_with("query limit")
}

/// 判断是否为传输/协议解析失败。
///
/// # 参数
/// - `raw`：错误文本
///
/// # 返回值
/// - `bool`：是否 transport
fn is_transport_message(raw: &str) -> bool {
    let lower = raw.to_ascii_lowercase();
    lower.contains("error sending request")
        || lower.contains("connection refused")
        || lower.contains("error decoding response")
        || lower.contains("error reading a body")
        || lower.contains("timed out")
        || lower.contains("dns error")
        || lower.contains("connection reset")
        || lower.contains("invalid json")
        || lower.contains("expected value")
        || lower.contains("eof while parsing")
}

#[cfg(test)]
mod tests;
