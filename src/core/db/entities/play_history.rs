use sea_orm::entity::prelude::*;

/// 最近播放历史实体（每 song 至多一行）。
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "play_history")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    /// 歌曲 ID（唯一）。
    pub song_id: i64,
    /// 最近播放时间（项目统一 `now_text` 秒字符串）。
    pub played_at: String,
    /// 可选来源标签。
    pub source: Option<String>,
}

/// 播放历史关联。
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::songs::Entity",
        from = "Column::SongId",
        to = "super::songs::Column::Id",
        on_update = "NoAction",
        on_delete = "Cascade"
    )]
    Song,
}

impl ActiveModelBehavior for ActiveModel {}
