use sea_orm_migration::prelude::*;

/// 新增 `play_history` 表：每 song 一行，记录最近播放时间。
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    /// 创建 `play_history` 表与索引。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：迁移结果
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .if_not_exists()
                    .table(PlayHistory::Table)
                    .col(pk_auto(PlayHistory::Id))
                    .col(big_integer(PlayHistory::SongId).not_null().unique_key())
                    .col(string_col(PlayHistory::PlayedAt).not_null())
                    .col(string_col(PlayHistory::Source))
                    .foreign_key(
                        ForeignKey::create()
                            .name("fk_play_history_song")
                            .from(PlayHistory::Table, PlayHistory::SongId)
                            .to(Songs::Table, Songs::Id)
                            .on_delete(ForeignKeyAction::Cascade),
                    )
                    .to_owned(),
            )
            .await?;

        manager
            .create_index(
                Index::create()
                    .if_not_exists()
                    .name("idx_play_history_played_at")
                    .table(PlayHistory::Table)
                    .col(PlayHistory::PlayedAt)
                    .to_owned(),
            )
            .await
    }

    /// 删除 `play_history` 表。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：回滚结果
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(PlayHistory::Table).to_owned())
            .await
    }
}

/// 生成整型自增主键列。
///
/// # 参数
/// - `column`：列标识
///
/// # 返回值
/// - `ColumnDef`：列定义
fn pk_auto<T>(column: T) -> ColumnDef
where
    T: IntoIden,
{
    ColumnDef::new(column)
        .big_integer()
        .not_null()
        .auto_increment()
        .primary_key()
        .to_owned()
}

/// 生成文本列定义。
///
/// # 参数
/// - `column`：列标识
///
/// # 返回值
/// - `ColumnDef`：列定义
fn string_col<T>(column: T) -> ColumnDef
where
    T: IntoIden,
{
    ColumnDef::new(column).string().to_owned()
}

/// 生成大整型列定义。
///
/// # 参数
/// - `column`：列标识
///
/// # 返回值
/// - `ColumnDef`：列定义
fn big_integer<T>(column: T) -> ColumnDef
where
    T: IntoIden,
{
    ColumnDef::new(column).big_integer().to_owned()
}

#[derive(DeriveIden)]
enum PlayHistory {
    Table,
    Id,
    SongId,
    PlayedAt,
    Source,
}

#[derive(DeriveIden)]
enum Songs {
    Table,
    Id,
}
