use sea_orm_migration::prelude::*;

/// 为 songs 表补充 LRC 时间轴缓存列。
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    /// 增加 `timed_lines_json` 列。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：迁移结果
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        add_column_if_missing(
            manager,
            "timed_lines_json",
            ColumnDef::new(Songs::TimedLinesJson).string().to_owned(),
        )
        .await
    }

    /// 回滚 `timed_lines_json` 列。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：回滚结果
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .alter_table(
                Table::alter()
                    .table(Songs::Table)
                    .drop_column(Songs::TimedLinesJson)
                    .to_owned(),
            )
            .await
    }
}

/// 为 `songs` 表追加一列；已存在则跳过。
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
    if manager.has_column("songs", column_name).await? {
        return Ok(());
    }

    match manager
        .alter_table(
            Table::alter()
                .table(Songs::Table)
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

#[derive(DeriveIden)]
enum Songs {
    Table,
    TimedLinesJson,
}
