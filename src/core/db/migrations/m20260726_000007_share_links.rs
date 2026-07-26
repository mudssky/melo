use sea_orm_migration::prelude::*;

/// 新增 `share_links`：限时只读分享凭证（仅存 token hash）。
#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    /// 创建 share_links 表。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：执行结果
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(ShareLinks::Table)
                    .if_not_exists()
                    .col(string_pk(ShareLinks::Id))
                    .col(string_col(ShareLinks::TokenHash).not_null())
                    .col(string_col(ShareLinks::ScopeKind).not_null())
                    .col(string_col(ShareLinks::ScopeRef).null())
                    .col(string_col(ShareLinks::ExpiresAt).not_null())
                    .col(string_col(ShareLinks::RevokedAt).null())
                    .col(string_col(ShareLinks::CreatedAt).not_null())
                    .col(string_col(ShareLinks::Label).null())
                    .col(
                        ColumnDef::new(ShareLinks::UseCount)
                            .integer()
                            .not_null()
                            .default(0),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("idx_share_links_token_hash")
                    .table(ShareLinks::Table)
                    .col(ShareLinks::TokenHash)
                    .unique()
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    /// 删除 share_links 表。
    ///
    /// # 参数
    /// - `manager`：迁移管理器
    ///
    /// # 返回值
    /// - `Result<(), DbErr>`：执行结果
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_table(Table::drop().table(ShareLinks::Table).to_owned())
            .await
    }
}

/// 主键文本列。
///
/// # 参数
/// - `column`：列标识
///
/// # 返回值
/// - `ColumnDef`：列定义
fn string_pk<T>(column: T) -> ColumnDef
where
    T: IntoIden,
{
    ColumnDef::new(column)
        .string()
        .not_null()
        .primary_key()
        .to_owned()
}

/// 可空/非空文本列基底。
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

#[derive(DeriveIden)]
enum ShareLinks {
    Table,
    Id,
    TokenHash,
    ScopeKind,
    ScopeRef,
    ExpiresAt,
    RevokedAt,
    CreatedAt,
    Label,
    UseCount,
}
