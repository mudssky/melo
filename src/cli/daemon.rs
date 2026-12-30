use crate::cli::args::DaemonCommand;
use crate::cli::observe::{ObservedDaemon, observe_read_only_daemon, print_unavailable_and_error};
use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::manager;
use crate::daemon::observe::{DaemonObservation, DoctorReport};

/// 执行 daemon 管理子命令。
///
/// # 参数
/// - `command`：daemon 子命令；`None` 时等价于 `start`
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn run_daemon_command(command: Option<DaemonCommand>) -> MeloResult<()> {
    let settings = Settings::load()?;
    let paths = crate::daemon::registry::runtime_paths()?;

    match command {
        Some(DaemonCommand::Status { json, verbose }) => {
            let observation = crate::daemon::observe::observe_with_paths(&settings, &paths).await?;
            if json {
                let formatted = serde_json::to_string_pretty(&observation)
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                println!("{formatted}");
            } else {
                println!("{}", format_status_human(&observation, verbose));
            }
        }
        Some(DaemonCommand::Logs { tail, snapshot }) => {
            if snapshot {
                let output = manager::read_logs_with_paths(&paths, tail).await?;
                println!("{output}");
            } else {
                let mut stdout = std::io::stdout();
                manager::follow_logs_with_paths(&paths, tail, &mut stdout).await?;
            }
        }
        Some(DaemonCommand::Docs { print, openapi }) => match observe_read_only_daemon().await? {
            ObservedDaemon::Running {
                docs_url,
                openapi_url,
                ..
            } => {
                let url = if openapi { openapi_url } else { docs_url };
                if print {
                    println!("{url}");
                } else {
                    open_in_browser(&url)?;
                }
            }
            ObservedDaemon::Unavailable { reason, hint } => {
                return Err(print_unavailable_and_error(&reason, &hint));
            }
        },
        Some(DaemonCommand::Doctor { json }) => {
            let observation = crate::daemon::observe::observe_with_paths(&settings, &paths).await?;
            let report = crate::daemon::observe::build_doctor_report(&observation);
            if json {
                let formatted = serde_json::to_string_pretty(&report)
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                println!("{formatted}");
            } else {
                println!("{}", format_doctor_human(&report));
            }
        }
        Some(DaemonCommand::Ps) => {
            let observation = crate::daemon::observe::observe_with_paths(&settings, &paths).await?;
            println!("{}", format_ps_human(&observation));
        }
        Some(DaemonCommand::Start) | None => {
            let result = manager::start(&settings).await?;
            println!("action: {}", result.action);
            println!("{}", format_status_human(&result.observation, true));
        }
        Some(DaemonCommand::Stop) => {
            let result = manager::stop(&settings).await?;
            println!("action: {}", result.action);
            println!("{}", format_status_human(&result.observation, true));
        }
        Some(DaemonCommand::Restart) => {
            let result = manager::restart(&settings).await?;
            println!("action: {}", result.action);
            println!("previous_instance: {:?}", result.previous.instance_id);
            println!("{}", format_status_human(&result.current, true));
        }
        Some(DaemonCommand::Run) => unreachable!("`daemon run` 由 src/cli/run.rs 直接接管"),
    }

    Ok(())
}

/// 使用平台默认方式打开 URL。
///
/// # 参数
/// - `url`：目标 URL
///
/// # 返回值
/// - `MeloResult<()>`：打开结果
fn open_in_browser(url: &str) -> MeloResult<()> {
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .status();

    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open").arg(url).status();

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let status = std::process::Command::new("xdg-open").arg(url).status();

    let status = status.map_err(|err| crate::core::error::MeloError::Message(err.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(crate::core::error::MeloError::Message(format!(
            "failed_to_open_url:{url}"
        )))
    }
}

/// 格式化人类可读的状态输出。
///
/// # 参数
/// - `observation`：统一观察结果
/// - `verbose`：是否显示更多字段
///
/// # 返回值
/// - `String`：渲染后的文本
pub fn format_status_human(observation: &DaemonObservation, verbose: bool) -> String {
    let mut lines = vec![
        format!("state: {:?}", observation.state),
        format!("pid: {:?}", observation.pid),
        format!("base_url: {:?}", observation.base_url),
        format!("backend: {:?}", observation.backend),
        format!("started_at: {:?}", observation.started_at),
        format!(
            "health: {}",
            if observation.health_ok {
                "healthy"
            } else {
                "unhealthy"
            }
        ),
    ];

    if verbose {
        lines.push(format!(
            "registration_path: {}",
            observation.registration_path
        ));
        lines.push(format!("instance_id: {:?}", observation.instance_id));
        lines.push(format!("process_exists: {}", observation.process_exists));
        lines.push(format!(
            "process_start_time_matches: {}",
            observation.process_start_time_matches
        ));
        lines.push(format!("log_path: {:?}", observation.log_path));
    }

    lines.join("\n")
}

/// 格式化人类可读的 doctor 输出。
///
/// # 参数
/// - `report`：诊断报告
///
/// # 返回值
/// - `String`：渲染后的文本
pub fn format_doctor_human(report: &DoctorReport) -> String {
    let mut lines = vec![format!("conclusion: {:?}", report.conclusion)];
    for check in &report.checks {
        lines.push(format!(
            "[{:?}] {}: {} ({})",
            check.level, check.code, check.summary, check.evidence
        ));
    }
    lines.join("\n")
}

/// 格式化 `daemon ps` 输出。
///
/// # 参数
/// - `observation`：统一观察结果
///
/// # 返回值
/// - `String`：渲染后的文本
pub fn format_ps_human(observation: &DaemonObservation) -> String {
    [
        format!("registered_pid: {:?}", observation.pid),
        format!("actual_pid: {:?}", observation.actual_pid),
        format!("process_path: {:?}", observation.actual_process_path),
        format!("instance_id: {:?}", observation.instance_id),
        format!(
            "process_start_time_matches: {}",
            observation.process_start_time_matches
        ),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests;
