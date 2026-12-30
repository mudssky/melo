//! 标签词典、自定义字段与批量修改的数据模型及名称规范化校验。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::core::error::{MeloError, MeloResult};
use crate::core::util::default_true;

/// 规范化标签名称：去除首尾空白、统一斜杠层级并清理空段（保留原始大小写供展示）。
///
/// # 参数
/// - `raw`：原始标签名（如 `"  Vtuber / AZKi  "`）
///
/// # 返回值
/// - `MeloResult<(String, String)>`：`(display_name, normalized_name)`
pub fn normalize_tag_name(raw: &str) -> MeloResult<(String, String)> {
    let segs: Vec<String> = raw
        .trim()
        .trim_start_matches('#')
        .replace('\\', "/")
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if segs.is_empty() {
        return Err(MeloError::Message("invalid_tag_name".to_string()));
    }
    let display = segs.join("/");
    let normalized = display.to_lowercase();
    Ok((display, normalized))
}

/// 规范化自定义字段键名（仅允许字母、数字、下划线与连字符，统一小写）。
///
/// # 参数
/// - `raw`：原始字段键名
///
/// # 返回值
/// - `MeloResult<String>`：规范化小写键名
pub fn normalize_custom_field_key(raw: &str) -> MeloResult<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(MeloError::Message(format!(
            "invalid_custom_field_key:{raw}"
        )));
    }
    Ok(trimmed)
}

/// 标签词典摘要项（含曲目引用数，供搜索联想、层级树与标签管理页共用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct TagSummary {
    /// 标签 ID。
    pub id: i64,
    /// 标签展示名称（支持层级路径，如 `Vtuber/AZKi`、`语言/日语`）。
    pub name: String,
    /// 归一化小写名称（用于去重与层级前缀查询）。
    pub normalized_name: String,
    /// 可选十六进制标签颜色（如 `#b57420`）。
    pub color: Option<String>,
    /// 可选说明备注。
    pub description: Option<String>,
    /// 关联曲目数。
    pub song_count: u64,
    /// 更新时间（RFC3339）。
    pub updated_at: String,
}

/// 创建标签请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct CreateTagRequest {
    /// 标签名（支持层级路径如 `Vtuber/AZKi`）。
    pub name: String,
    /// 可选颜色（如 `#0f8a64`）。
    #[serde(default)]
    pub color: Option<String>,
    /// 可选描述。
    #[serde(default)]
    pub description: Option<String>,
}

/// 更新/重命名标签请求。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct UpdateTagRequest {
    /// 新标签名（若与其他已有标签冲突返回 `tag_conflict`）。
    #[serde(default)]
    pub name: Option<String>,
    /// 更新颜色（传空字符串可清除）。
    #[serde(default)]
    pub color: Option<String>,
    /// 更新描述（传空字符串可清除）。
    #[serde(default)]
    pub description: Option<String>,
}

/// 合并同义标签请求（将 `source_tag_id` 下全部曲目无损迁入 `target_tag_id` 并删除源标签）。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct MergeTagsRequest {
    /// 被合并的源标签 ID（合并后删除）。
    pub source_tag_id: i64,
    /// 保留的目标标签 ID。
    pub target_tag_id: i64,
}

/// 合并同义标签响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MergeTagsResponse {
    /// 保留的目标标签最新快照。
    pub target: TagSummary,
    /// 从源标签迁移或去重合并的曲目关联数。
    pub affected_songs: u64,
}

/// 批量给多首曲目增删标签请求。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct BatchAssignTagsRequest {
    /// 目标歌曲 ID 列表。
    pub song_ids: Vec<i64>,
    /// 要追加的标签名列表（不存在时自动创建入词典）。
    #[serde(default)]
    pub add_tags: Vec<String>,
    /// 要移除的标签名列表。
    #[serde(default)]
    pub remove_tags: Vec<String>,
}

/// 批量增删标签响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct BatchAssignTagsResponse {
    /// 处理的歌曲数。
    pub song_count: usize,
    /// 新增的关联条数。
    pub added_links: u64,
    /// 移除的关联条数。
    pub removed_links: u64,
}

/// 单首曲目的自定义 KV 字段条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CustomFieldItem {
    /// 字段键名（小写，如 `vtubername`）。
    pub key: String,
    /// 字段值。
    pub value: String,
    /// 来源（`manual` / `embedded` / `beets_import`）。
    pub source: String,
    /// 最近更新时间。
    pub updated_at: String,
}

/// 曲库中已发现的自定义字段键汇总（供可视化条件构造器自动发现字段与值联想）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct CustomFieldKeySummary {
    /// 字段键名。
    pub key: String,
    /// 拥有该字段的曲目数量。
    pub song_count: u64,
    /// 高频示例值列表（按出现频次倒序，最多 12 个）。
    pub top_values: Vec<String>,
}

/// 单首曲目全字段原子嵌入音频本体结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EmbedSongAllResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 写入的音频文件路径。
    pub path: String,
    /// 嵌入的自定义标签数量。
    pub embedded_tag_count: usize,
    /// 嵌入的自定义 KV 字段数量。
    pub embedded_field_count: usize,
}

/// 增强曲目摘要（附带扩展标准字段、标签列表与自定义字段，供 `melo library ls` 与智能拉歌构造器实时预览共用）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct EnrichedSongItem {
    /// 歌曲 ID。
    pub id: i64,
    /// 标题。
    pub title: String,
    /// 艺术家。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 发行年份（优先单曲年份，缺省回退专辑年份）。
    pub year: Option<i32>,
    /// 流派。
    pub genre: Option<String>,
    /// BPM 节拍速度。
    pub bpm: Option<u32>,
    /// 语言。
    pub language: Option<String>,
    /// 主内容分组。
    pub grouping: Option<String>,
    /// 作曲。
    pub composer: Option<String>,
    /// 作词。
    pub lyricist: Option<String>,
    /// 编曲。
    pub arranger: Option<String>,
    /// 备注。
    pub comment: Option<String>,
    /// 音频格式（如 `flac` / `mp3`）。
    pub format: Option<String>,
    /// 时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 歌词来源类型。
    pub lyrics_source_kind: String,
    /// 是否红心喜欢。
    pub is_favorite: bool,
    /// 半星评分（`0..=10`）。
    pub rating: u8,
    /// 磁盘绝对路径。
    pub path: String,
    /// 相对曲库根路径。
    pub relative_path: Option<String>,
    /// 所属自定义标签名列表。
    pub tags: Vec<String>,
    /// 自定义 KV 字段映射。
    pub custom_fields: BTreeMap<String, String>,
}

/// 增强查询响应（含汇总时长、平均 BPM 与分页命中明细）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct EnrichedSongQueryResponse {
    /// 实际解析的 SmartQuery 文本。
    pub query: String,
    /// 命中曲目总数。
    pub total: usize,
    /// 命中全部曲目的预计总时长（秒）。
    pub total_duration_seconds: f64,
    /// 命中曲目中含 BPM 项的平均 BPM。
    pub average_bpm: Option<u32>,
    /// 命中全部曲目的有序 ID 列表（最多 2000 条，便于前端一键拉起整批临时队列）。
    pub matched_song_ids: Vec<i64>,
    /// 当前页增强曲目列表。
    pub items: Vec<EnrichedSongItem>,
}

/// 批量修改曲目元数据/标签/自定义字段请求（对应 `melo library modify` 与批量打标）。
#[derive(Debug, Clone, Default, Deserialize, Serialize, ToSchema)]
pub struct ModifySongsRequest {
    /// 可选 SmartQuery 筛选表达式（与 `song_ids` 至少提供其一）。
    #[serde(default)]
    pub query: Option<String>,
    /// 可选显式歌曲 ID 列表。
    #[serde(default)]
    pub song_ids: Option<Vec<i64>>,
    /// 待批量设置的标准字段映射（支持 `title`/`artist`/`album`/`genre`/`year`/`bpm`/`language`/`grouping`/`comment`/`composer`/`lyricist`/`arranger`/`compilation`/`isrc`/`musicbrainz_track_id`；传空字符串表示清空可选字段）。
    #[serde(default)]
    pub set_fields: BTreeMap<String, String>,
    /// 要追加的自定义标签名列表。
    #[serde(default)]
    pub add_tags: Vec<String>,
    /// 要移除的自定义标签名列表。
    #[serde(default)]
    pub remove_tags: Vec<String>,
    /// 要设置的自定义 KV 字段映射。
    #[serde(default)]
    pub set_custom_fields: BTreeMap<String, String>,
    /// 要删除的自定义 KV 字段键列表。
    #[serde(default)]
    pub unset_custom_fields: Vec<String>,
    /// 修改后是否同步原子嵌入音频文件本体（默认 `false` 仅快写 SQLite；`true` 受只读保护限制）。
    #[serde(default)]
    pub embed: bool,
    /// 演练预览模式（默认 `true`，仅返回变更 Diff 不修改数据库与磁盘）。
    #[serde(default = "default_true")]
    pub dry_run: bool,
    /// 返回明细条目上限（默认 200）。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 单首曲目在批量修改中的变更预览/结果条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ModifySongDiffItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 相对路径或绝对路径。
    pub path: String,
    /// 变更项描述列表（如 `grouping: None -> "Vtuber/AZKi"`、`+tag:语言/日语`）。
    pub changes: Vec<String>,
    /// 若请求 `embed=true` 时是否会因只读保护被阻断。
    pub read_only_blocked: bool,
    /// 实际执行后的嵌入状态（仅 `dry_run=false` 且 `embed=true` 时有值）。
    pub embedded: bool,
    /// 单曲执行错误（若有）。
    pub error: Option<String>,
}

/// 批量修改预览或执行响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ModifySongsResponse {
    /// 是否为演练预览。
    pub dry_run: bool,
    /// 命中的总曲目数。
    pub matched_songs: usize,
    /// 发生实际改动的曲目数。
    pub changed_songs: usize,
    /// 若 `embed=true`，实际原子嵌入成功的曲目数。
    pub embedded_songs: usize,
    /// 因只读保护被阻断的曲目数。
    pub read_only_blocked_count: usize,
    /// 失败条数。
    pub failed_songs: usize,
    /// 明细条目（按 `limit` 截断）。
    pub items: Vec<ModifySongDiffItem>,
}
