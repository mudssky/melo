use std::ffi::OsString;
use std::io::IsTerminal;

use crate::cli::output::{OutputFormat, parse_format};
use crate::core::config::settings::LoggingLevel;
use crate::core::error::{MeloError, MeloResult};
use crate::core::logging::CliLogOverrides;

/// 预解析后的参数集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedArgs {
    /// 保留给 Clap 的参数数组。
    pub clap_args: Vec<OsString>,
    /// 保留给预分发逻辑的参数数组。
    pub dispatch_args: Vec<OsString>,
    /// 从原始参数提取出的日志覆盖项。
    pub logging: CliLogOverrides,
    /// 全局输出格式（交互终端默认 Human，非 TTY/管道默认 Pretty JSON）。
    pub output_format: OutputFormat,
}

/// 根据 stdout 是否为交互终端推导未显式指定 `--format` 时的默认输出格式。
///
/// # 参数
/// - `stdout_is_tty`：当前 stdout 是否连接到交互终端
///
/// # 返回值
/// - `OutputFormat`：交互终端返回 `Human`，非 TTY 管道/脚本/Agent 返回 `Pretty`
pub fn resolve_default_output_format(stdout_is_tty: bool) -> OutputFormat {
    if stdout_is_tty {
        OutputFormat::Human
    } else {
        OutputFormat::Pretty
    }
}

/// 在进入 Clap 与预分发前提取全局日志参数与输出格式。
///
/// 前导全局 flag：`--verbose` / `--log-level` / `--json` / `--format` 等。
/// 子命令之后仍允许出现 `--format` / `--format=`，避免 Agent 只能写在命令前。
/// 子命令后的 `--json` **不**剥离，以免抢走 `daemon status --json`。
/// 未显式指定格式时：交互终端自动默认 `Human`，非 TTY 管道默认 `Pretty`（保持脚本与测试兼容）。
///
/// # 参数
/// - `raw_args`：原始命令行参数
///
/// # 返回值
/// - `MeloResult<PreparedArgs>`：剥离全局参数后的参数集合
pub fn prepare_args(raw_args: &[OsString]) -> MeloResult<PreparedArgs> {
    prepare_args_with_tty(raw_args, std::io::stdout().is_terminal())
}

/// 支持注入 `stdout_is_tty` 的参数预解析入口（便于单元测试验证 TTY / 非 TTY 默认格式）。
///
/// # 参数
/// - `raw_args`：原始命令行参数
/// - `stdout_is_tty`：stdout 是否为交互终端
///
/// # 返回值
/// - `MeloResult<PreparedArgs>`：剥离全局参数后的参数集合
pub fn prepare_args_with_tty(
    raw_args: &[OsString],
    stdout_is_tty: bool,
) -> MeloResult<PreparedArgs> {
    let mut clap_args = Vec::with_capacity(raw_args.len());
    let mut dispatch_args = Vec::with_capacity(raw_args.len());
    let mut logging = CliLogOverrides::default();
    let mut explicit_format: Option<OutputFormat> = None;

    if let Some(program) = raw_args.first() {
        clap_args.push(program.clone());
        dispatch_args.push(program.clone());
    }

    let mut index = 1usize;
    let mut parsing_leading_globals = true;
    while index < raw_args.len() {
        let Some(current) = raw_args[index].to_str() else {
            clap_args.push(raw_args[index].clone());
            dispatch_args.push(raw_args[index].clone());
            parsing_leading_globals = false;
            index += 1;
            continue;
        };

        // 子命令后的 --format 仍可剥离；其它全局日志 flag 仅前导生效。
        if !parsing_leading_globals {
            if current == "--format" {
                let value = raw_args
                    .get(index + 1)
                    .and_then(|item| item.to_str())
                    .ok_or_else(|| MeloError::Message("missing_output_format_value".to_string()))?;
                explicit_format = Some(parse_format(value)?);
                index += 2;
                continue;
            }
            if let Some(value) = current.strip_prefix("--format=") {
                explicit_format = Some(parse_format(value)?);
                index += 1;
                continue;
            }
            clap_args.push(raw_args[index].clone());
            dispatch_args.push(raw_args[index].clone());
            index += 1;
            continue;
        }

        match current {
            "--verbose" => {
                logging.verbose = true;
                index += 1;
            }
            "--no-log-prefix" => {
                logging.no_log_prefix = true;
                index += 1;
            }
            "--json" => {
                // 全局简写：等价于 --format json（仅前导，避免与 daemon --json 冲突）
                explicit_format = Some(OutputFormat::Json);
                index += 1;
            }
            "--format" => {
                let value = raw_args
                    .get(index + 1)
                    .and_then(|item| item.to_str())
                    .ok_or_else(|| MeloError::Message("missing_output_format_value".to_string()))?;
                explicit_format = Some(parse_format(value)?);
                index += 2;
            }
            flag if flag.starts_with("--format=") => {
                let value = flag.trim_start_matches("--format=");
                explicit_format = Some(parse_format(value)?);
                index += 1;
            }
            "--log-level" => {
                let value = raw_args
                    .get(index + 1)
                    .and_then(|item| item.to_str())
                    .ok_or_else(|| MeloError::Message("missing_log_level_value".to_string()))?;
                logging.log_level = Some(parse_level(value)?);
                index += 2;
            }
            "--daemon-log-level" => {
                let value = raw_args
                    .get(index + 1)
                    .and_then(|item| item.to_str())
                    .ok_or_else(|| {
                        MeloError::Message("missing_daemon_log_level_value".to_string())
                    })?;
                logging.daemon_log_level = Some(parse_level(value)?);
                index += 2;
            }
            _ => {
                clap_args.push(raw_args[index].clone());
                dispatch_args.push(raw_args[index].clone());
                parsing_leading_globals = false;
                index += 1;
            }
        }
    }

    let output_format =
        explicit_format.unwrap_or_else(|| resolve_default_output_format(stdout_is_tty));

    Ok(PreparedArgs {
        clap_args,
        dispatch_args,
        logging,
        output_format,
    })
}

/// 解析日志等级文本。
///
/// # 参数
/// - `value`：命令行中的等级字符串
///
/// # 返回值
/// - `MeloResult<LoggingLevel>`：解析后的日志等级
fn parse_level(value: &str) -> MeloResult<LoggingLevel> {
    value
        .parse()
        .map_err(|_| MeloError::Message(format!("unsupported_log_level:{value}")))
}

#[cfg(test)]
mod tests;
