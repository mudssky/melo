use sea_orm_migration::prelude::*;

/// 为播放会话补充循环与随机模式字段。
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    /// 为 `player_sessions` 增加 `repeat_mode` 与 `shuffle_enabled`。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：迁移结果
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        // 共享测试库 / 并发 init 时可能已有列，保证幂等。
        add_column_if_missing(
            manager,
            "repeat_mode",
            ColumnDef::new(PlayerSessions::RepeatMode)
                .string()
                .not_null()
                .default("off")
                .to_owned(),
        )
        .await?;
        add_column_if_missing(
            manager,
            "shuffle_enabled",
            ColumnDef::new(PlayerSessions::ShuffleEnabled)
                .boolean()
                .not_null()
                .default(false)
                .to_owned(),
        )
        .await?;
        Ok(())
    }

    /// 回滚 `player_sessions` 新增的模式字段。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：回滚结果
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        drop_column(manager, PlayerSessions::ShuffleEnabled).await?;
        drop_column(manager, PlayerSessions::RepeatMode).await?;
        Ok(())
    }
}

/// 为 `player_sessions` 表追加一列；已存在则跳过。
///
/// # 参数
/// - `manager`：迁移管理器
/// - `column_name`：列名
/// - `column`：列定义
///
/// # 返回值
/// - `Result<(), DbErr>`：追加结果
async fn add_column_if_missing(
    manager: &SchemaManager<'_>,
    column_name: &str,
    column: ColumnDef,
) -> Result<(), DbErr> {
    if manager.has_column("player_sessions", column_name).await? {
        return Ok(());
    }

    match manager
        .alter_table(
            Table::alter()
                .table(PlayerSessions::Table)
                .add_column(column)
                .to_owned(),
        )
        .await
    {
        Ok(()) => Ok(()),
        Err(err) if is_duplicate_column_error(&err) => Ok(()),
        Err(err) => Err(err),
    }
}

/// 判断是否为“列已存在”类错误。
///
/// # 参数
/// - `err`：数据库错误
///
/// # 返回值
/// - `bool`：是否为重复列错误
fn is_duplicate_column_error(err: &DbErr) -> bool {
    let text = err.to_string().to_ascii_lowercase();
    text.contains("duplicate column") || text.contains("already exists")
}

/// 从 `player_sessions` 表删除一列。
///
/// # 参数
/// - `manager`：迁移管理器
/// - `column`：列标识
///
/// # 返回值
/// - `Result<(), DbErr>`：删除结果
async fn drop_column(manager: &SchemaManager<'_>, column: PlayerSessions) -> Result<(), DbErr> {
    manager
        .alter_table(
            Table::alter()
                .table(PlayerSessions::Table)
                .drop_column(column)
                .to_owned(),
        )
        .await
}

#[derive(DeriveIden)]
enum PlayerSessions {
    Table,
    RepeatMode,
    ShuffleEnabled,
}
