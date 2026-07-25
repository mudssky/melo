use std::path::{Path, PathBuf};
use std::process::Command;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

/// 执行 `db import-beets`：薄包装 `scripts/beets_to_melo.py`。
///
/// # 参数
/// - `src`：beets SQLite 路径
/// - `dest`：可选目标 Melo 库；缺省取生效配置
/// - `dry_run`：仅打印计划，不调用脚本
///
/// # 返回值
/// - `MeloResult<()>`：成功时打印 JSON 摘要；失败时带清晰错误
pub async fn run_import_beets(src: &str, dest: Option<&str>, dry_run: bool) -> MeloResult<()> {
    let settings = Settings::load()?;
    let src_path = PathBuf::from(src);
    let dest_path = match dest {
        Some(path) => PathBuf::from(path),
        None => settings.database.path.as_std_path().to_path_buf(),
    };

    if !src_path.is_file() {
        return Err(MeloError::Message(format!(
            "beets database not found: {}",
            src_path.display()
        )));
    }

    let script = resolve_beets_script()?;

    if dry_run {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": true,
                "dry_run": true,
                "src": src_path.display().to_string(),
                "dest": dest_path.display().to_string(),
                "script": script.display().to_string(),
            }))
            .map_err(|err| MeloError::Message(err.to_string()))?
        );
        return Ok(());
    }

    let python = resolve_python_executable();
    let output = Command::new(&python)
        .arg(&script)
        .arg("--src")
        .arg(&src_path)
        .arg("--dest")
        .arg(&dest_path)
        .output()
        .map_err(|err| {
            MeloError::Message(format!(
                "failed to launch `{python} {}`: {err}",
                script.display()
            ))
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|value| value.to_string())
            .unwrap_or_else(|| "signal".to_string());
        let mut detail = format!(
            "beets import failed (exit {code}) via `{} {} --src {} --dest {}`",
            python,
            script.display(),
            src_path.display(),
            dest_path.display()
        );
        if !stderr.is_empty() {
            detail.push_str(": ");
            detail.push_str(&stderr);
        } else if !stdout.is_empty() {
            detail.push_str(": ");
            detail.push_str(&stdout);
        }
        return Err(MeloError::Message(detail));
    }

    // 优先透传脚本 stdout（已是 JSON）；若脚本无输出则由包装层补一份摘要。
    if !stdout.is_empty() {
        println!("{stdout}");
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": true,
                "dry_run": false,
                "src": src_path.display().to_string(),
                "dest": dest_path.display().to_string(),
                "script": script.display().to_string(),
            }))
            .map_err(|err| MeloError::Message(err.to_string()))?
        );
    }

    if !stderr.is_empty() {
        eprintln!("{stderr}");
    }

    Ok(())
}

/// 解析 beets 迁移脚本路径。
///
/// 查找顺序：
/// 1. 环境变量 `MELO_BEETS_SCRIPT`
/// 2. 编译期仓库根 `CARGO_MANIFEST_DIR/scripts/beets_to_melo.py`
/// 3. 当前工作目录 `scripts/beets_to_melo.py`
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `MeloResult<PathBuf>`：存在的脚本路径
pub fn resolve_beets_script() -> MeloResult<PathBuf> {
    if let Ok(path) = std::env::var("MELO_BEETS_SCRIPT") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Ok(candidate);
        }
        return Err(MeloError::Message(format!(
            "MELO_BEETS_SCRIPT points to missing file: {}",
            candidate.display()
        )));
    }

    let candidates = [
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/beets_to_melo.py"),
        PathBuf::from("scripts/beets_to_melo.py"),
    ];

    for candidate in candidates {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    Err(MeloError::Message(
        "scripts/beets_to_melo.py not found; set MELO_BEETS_SCRIPT to the script path".to_string(),
    ))
}

/// 选择 Python 解释器。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：可执行名（优先 `python3`，Windows 回退 `python`）
fn resolve_python_executable() -> String {
    if let Ok(path) = std::env::var("MELO_PYTHON")
        && !path.trim().is_empty()
    {
        return path;
    }
    if cfg!(windows) {
        "python".to_string()
    } else {
        "python3".to_string()
    }
}

/// 供测试使用：确认路径参数会被规范化展示。
///
/// # 参数
/// - `path`：任意路径
///
/// # 返回值
/// - `String`：展示用路径
pub fn display_path(path: &Path) -> String {
    path.display().to_string()
}

#[cfg(test)]
mod tests;
