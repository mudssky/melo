use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::Command;

use crate::cli::args::ConfigCommand;
use crate::cli::observe::{ObservedDaemon, observe_read_only_daemon};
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
        ConfigCommand::Show { server, local } => {
            if !local {
                match observe_read_only_daemon().await? {
                    ObservedDaemon::Running { client, .. } => {
                        match client
                            .get_json::<serde_json::Value>("/api/system/config")
                            .await
                        {
                            Ok(mut server_value) => {
                                if let Some(obj) = server_value.as_object_mut() {
                                    obj.insert(
                                        "scope".to_string(),
                                        serde_json::Value::String("server".to_string()),
                                    );
                                }
                                let formatted = serde_json::to_string_pretty(&server_value)
                                    .map_err(|err| MeloError::Message(err.to_string()))?;
                                println!("{formatted}");
                                return Ok(());
                            }
                            Err(err) if server => return Err(err),
                            Err(_) => {}
                        }
                    }
                    ObservedDaemon::Unavailable { reason, hint } if server => {
                        return Err(MeloError::Message(format!(
                            "无法连接运行中的 Melo 服务端（{reason}）：{hint}"
                        )));
                    }
                    ObservedDaemon::Unavailable { .. } => {}
                }
            }

            let settings = Settings::load()?;
            let mut value = crate::api::system::public_settings_value(&settings);
            if let Some(obj) = value.as_object_mut() {
                obj.insert(
                    "scope".to_string(),
                    serde_json::Value::String("local".to_string()),
                );
            }
            // 输出脱敏后的生效配置与解析路径来源，便于脚本与人工审阅。
            let formatted = serde_json::to_string_pretty(&value)
                .map_err(|err| MeloError::Message(err.to_string()))?;
            println!("{formatted}");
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
            let settings = Settings::load()?;
            println!(
                "ok ({}, source={}, exists={})",
                settings.runtime_meta.config_path.display(),
                settings.runtime_meta.config_source.as_str(),
                settings.runtime_meta.config_exists
            );
        }
    }

    Ok(())
}

/// 解析当前生效的配置文件路径（统一委托给 `paths::resolve_config_location`）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PathBuf`：配置文件路径
fn resolve_config_path() -> PathBuf {
    paths::resolve_config_location().path
}
