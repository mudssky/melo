use crate::core::db::connection::connect_path;
use crate::core::error::{MeloError, MeloResult};

/// 执行 SQLite `VACUUM`。
///
/// # 参数
/// - `path`：数据库路径
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub async fn vacuum(path: &std::path::Path) -> MeloResult<()> {
    let pool = connect_path(path).await?;
    sqlx::query("VACUUM")
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

/// 复制数据库文件作为备份。
///
/// # 参数
/// - `path`：源数据库路径
/// - `dest`：目标备份路径
///
/// # 返回值
/// - `MeloResult<()>`：执行结果
pub fn backup(path: &std::path::Path, dest: &std::path::Path) -> MeloResult<()> {
    std::fs::copy(path, dest)
        .map(|_| ())
        .map_err(|err| MeloError::Message(err.to_string()))
}
