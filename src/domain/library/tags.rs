//! 曲目标签词典、自定义 KV 字段、增强查询与批量修改模块入口。

mod catalog;
mod modify;
mod query_embed;
mod types;

#[cfg(test)]
use crate::core::error::MeloError;
#[cfg(test)]
use crate::domain::library::query::{SortOrder, TrackSortBy};

pub use catalog::{
    batch_assign_tags, create_tag, delete_tag, find_tag_id_by_name, get_song_custom_fields,
    get_song_tags, get_tag_by_id, list_custom_field_keys, list_tags, merge_tags,
    set_song_custom_fields, set_song_tags, update_tag,
};
pub(crate) use catalog::{sync_embedded_custom_fields_in_tx, sync_embedded_tags_in_tx};
pub use modify::modify_library_songs;
pub use query_embed::{embed_song_all_to_audio, query_songs_enriched};
pub(crate) use query_embed::{load_song_custom_fields_map, load_song_tags_map};
pub use types::{
    BatchAssignTagsRequest, BatchAssignTagsResponse, CreateTagRequest, CustomFieldItem,
    CustomFieldKeySummary, EmbedSongAllResult, EnrichedSongItem, EnrichedSongQueryResponse,
    MergeTagsRequest, MergeTagsResponse, ModifySongDiffItem, ModifySongsRequest,
    ModifySongsResponse, TagSummary, UpdateTagRequest, normalize_custom_field_key,
    normalize_tag_name,
};

#[cfg(test)]
mod tests;
