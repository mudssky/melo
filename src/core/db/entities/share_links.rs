use sea_orm::entity::prelude::*;

/// 只读分享链接实体。
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "share_links")]
pub struct Model {
    /// 公开 id（uuid）。
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    /// SHA-256 hex（不存明文 token）。
    pub token_hash: String,
    /// `library` 或 `playlist`。
    pub scope_kind: String,
    /// playlist 名；library 时为 None。
    pub scope_ref: Option<String>,
    /// 过期时间 RFC3339。
    pub expires_at: String,
    /// 撤销时间；非空即失效。
    pub revoked_at: Option<String>,
    /// 创建时间。
    pub created_at: String,
    /// 可选备注。
    pub label: Option<String>,
    /// 使用次数（鉴权命中时递增，尽力而为）。
    pub use_count: i64,
}

/// 分享链接关联。
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
