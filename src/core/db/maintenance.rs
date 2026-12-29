use std::path::Path;

use crate::core::db::connection::connect_path;
use crate::core::error::{MeloError, MeloResult};

#[cfg(test)]
mod tests;

/// 执行 SQLite `VACUUM`。
///
/// # 参数
/// - `path`：数据库路径
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn vacuum(path: &Path) -> MeloResult<()> {
    let pool = connect_path(path).await?;
    sqlx::query("VACUUM")
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

/// 在线安全热备份 SQLite 数据库（基于 `VACUUM INTO` + 同目录临时文件原子替换）。
///
/// 相比直接 `fs::copy`，`VACUUM INTO` 在 WAL 模式与 daemon 运行期间依然能产出完整、
/// 一致且无碎片化的独立数据库快照，不会遗漏未 checkpoint 的 WAL 帧。
///
/// # 参数
/// - `path`：源数据库路径
/// - `dest`：目标备份路径（已存在时原子覆盖）
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn backup(path: &Path, dest: &Path) -> MeloResult<()> {
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| MeloError::Message(err.to_string()))?;
    }

    let file_name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("melo.db.backup");
    let staging = dest.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    let staging_str = staging
        .to_str()
        .ok_or_else(|| MeloError::Message("backup_dest_not_utf8".to_string()))?;

    let pool = connect_path(path).await?;
    let result = sqlx::query("VACUUM INTO ?")
        .bind(staging_str)
        .execute(&pool)
        .await;
    pool.close().await;

    if let Err(err) = result {
        let _ = std::fs::remove_file(&staging);
        return Err(MeloError::Message(format!("db_backup_failed: {err}")));
    }

    if let Err(err) = std::fs::rename(&staging, dest) {
        let _ = std::fs::remove_file(&staging);
        return Err(MeloError::Message(format!(
            "db_backup_rename_failed: {err}"
        )));
    }
    Ok(())
}

/// 执行 SQLite WAL `TRUNCATE` checkpoint，用于 daemon 收到 `SIGTERM` 等优雅停机时落盘收口。
///
/// # 参数
/// - `path`：数据库路径
///
/// # 返回值
/// - `MeloResult<()>`：checkpoint 执行结果
pub async fn checkpoint_wal(path: &Path) -> MeloResult<()> {
    if !path.exists() {
        return Ok(());
    }
    let pool = connect_path(path).await?;
    let res = sqlx::query_as::<_, (i64, i64, i64)>("PRAGMA wal_checkpoint(TRUNCATE)")
        .fetch_one(&pool)
        .await;
    pool.close().await;
    match res {
        Ok((0, _, _)) => Ok(()),
        Ok((_, frames, done)) => Err(MeloError::Message(format!(
            "db_wal_checkpoint_busy: {done}/{frames}"
        ))),
        Err(err) => Err(MeloError::Message(format!(
            "db_wal_checkpoint_failed: {err}"
        ))),
    }
}
