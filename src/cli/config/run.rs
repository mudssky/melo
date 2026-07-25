use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::Command;

use crate::cli::args::ConfigCommand;
use crate::core::config::paths;
use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

/// 执行配置相关 CLI 子命令。
///
/// # 参数
/// - `command`：配置子命令
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn run_config_command(command: ConfigCommand) -> MeloResult<()> {
    match command {
        ConfigCommand::Show => {
            let settings = Settings::load()?;
            let value = crate::api::system::public_settings_value(&settings);
            // 输出脱敏后的生效配置，便于脚本与人工审阅。
            println!("{}", serde_json::to_string_pretty(&value).unwrap());
        }
        ConfigCommand::Edit => {
            let path = resolve_config_path();
            if !path.exists() {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|err| {
                        MeloError::Message(format!("failed to create config directory: {err}"))
                    })?;
                }
                std::fs::write(&path, "").map_err(|err| {
                    MeloError::Message(format!("failed to create config file: {err}"))
                })?;
            }

            // 无 TTY / 未设置编辑器时不阻塞，只打印路径让调用方自行处理。
            if !std::io::stdin().is_terminal() {
                println!("{}", path.display());
                return Ok(());
            }

            let editor = std::env::var("EDITOR")
                .or_else(|_| std::env::var("VISUAL"))
                .unwrap_or_else(|_| "vi".to_string());
            let status = Command::new(&editor).arg(&path).status().map_err(|err| {
                MeloError::Message(format!("failed to launch editor `{editor}`: {err}"))
            })?;
            if !status.success() {
                return Err(MeloError::Message(format!(
                    "editor `{editor}` exited with status {status}"
                )));
            }
            println!("{}", path.display());
        }
        ConfigCommand::Validate => {
            Settings::load()?;
            println!("ok");
        }
    }

    Ok(())
}

/// 解析当前生效的配置文件路径。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PathBuf`：配置文件路径
fn resolve_config_path() -> PathBuf {
    std::env::var("MELO_CONFIG_PATH")
        .or_else(|_| std::env::var("MELO_CONFIG"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| paths::default_config_path())
}
