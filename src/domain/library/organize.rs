use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use utoipa::ToSchema;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::assets::{
    SIDECAR_COVER_EXTENSIONS, SIDECAR_DIR_COVER_NAMES, SIDECAR_LYRICS_EXTENSIONS,
    SidecarCoverScope, find_cover_match,
};
use crate::domain::library::repository::{LibraryRepository, LibraryRootRecord};

#[cfg(test)]
mod tests;

/// 单段文件名/目录名的 UTF-8 安全最大字节数（预留空间给扩展名与冲突后缀 ` (2)`）。
const MAX_SEGMENT_BYTES: usize = 180;
/// 预览返回的最大明细条目默认上限。
const DEFAULT_PREVIEW_LIMIT: usize = 5_000;
/// Windows 跨平台保留设备文件名（不区分大小写）。
const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
/// 跨进程/线程唯一的临时文件名递增计数器。
static TEMP_NONCE: AtomicU64 = AtomicU64::new(1);

/// 常见音频文件扩展名集合（用于判断目录内是否存在其他音频，避免误移目录共享封面）。
const AUDIO_EXTENSIONS: [&str; 12] = [
    "mp3", "flac", "wav", "m4a", "aac", "ogg", "opus", "aiff", "aif", "wma", "ape", "wv",
];

/// 重名冲突消歧策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeConflictPolicy {
    /// 自动追加 ` (2)`、` (3)` 等编号消歧，绝不覆盖已有文件（默认）。
    #[default]
    Suffix,
    /// 遇到冲突直接跳过，不移动该曲目。
    Skip,
}

/// 预览条目处理状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeItemStatus {
    /// 按模板正常移动或重命名。
    Move,
    /// 触发冲突消歧（追加编号后缀）后移动。
    ConflictRenamed,
    /// 源路径已与目标路径一致（幂等跳过）。
    Unchanged,
    /// 源路径或目标路径受只读保护（仅可预览，禁止执行）。
    SkippedReadOnly,
    /// 命中重名冲突且策略为 `skip`。
    SkippedConflict,
    /// 磁盘源音频文件不存在。
    SkippedMissing,
    /// 未归属任何已注册曲库根目录且未指定 `target_root_id`。
    SkippedNoRoot,
}

/// 联动 Sidecar 文件操作类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrganizeSidecarAction {
    /// 单曲同名歌词随音频成组移动/重命名。
    MoveLyrics,
    /// 单曲同名专属封面随音频成组移动/重命名。
    MoveCover,
    /// 目录共享封面（如 `cover.jpg`）在目标目录无封面时按需复制（原文件保留不动）。
    CopyDirCover,
}

/// 单条联动 Sidecar 文件变更计划。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizeSidecarPlan {
    /// 操作类型。
    pub action: OrganizeSidecarAction,
    /// 原始文件路径。
    pub source_path: String,
    /// 目标文件路径。
    pub target_path: String,
}

/// 单首曲目的路径整理预览条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizePreviewItem {
    /// 歌曲 ID（`songs.id`）。
    pub song_id: i64,
    /// 歌曲标题。
    pub title: String,
    /// 艺术家名。
    pub artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 源路径（绝对路径）。
    pub source_path: String,
    /// 目标路径（绝对路径；若无根目录归属则与源路径一致）。
    pub target_path: String,
    /// 相对源曲库根路径（便于 Diff 紧凑展示）。
    pub source_relative: String,
    /// 相对目标曲库根路径。
    pub target_relative: String,
    /// 源曲库根目录 ID。
    pub source_root_id: Option<i64>,
    /// 目标曲库根目录 ID。
    pub target_root_id: Option<i64>,
    /// 计划状态。
    pub status: OrganizeItemStatus,
    /// 人类可读的说明或跳过/冲突原因。
    pub reason: Option<String>,
    /// 随该音频成组联动的 Sidecar 清单。
    pub sidecars: Vec<OrganizeSidecarPlan>,
}

/// 内置路径整理预设模板说明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizeTemplatePreset {
    /// 稳定预设标识。
    pub id: String,
    /// 中文展示名称。
    pub label: String,
    /// 模板表达式。
    pub template: String,
    /// 适用场景说明。
    pub description: String,
}

/// 模板可用变量元信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizeTemplateVariable {
    /// 变量名（不含 `{{}}`）。
    pub name: String,
    /// 插入片段（含 `{{}}`）。
    pub token: String,
    /// 字段说明。
    pub description: String,
    /// 示例值。
    pub example: String,
}

/// 预设模板与变量目录响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizePresetsResponse {
    /// 内置预设列表。
    pub presets: Vec<OrganizeTemplatePreset>,
    /// 支持的模板变量列表。
    pub variables: Vec<OrganizeTemplateVariable>,
}

/// 按条件匹配优先级的路径整理规则（类似升级版 beets `paths:`，自上而下按首条命中生效）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizePathRule {
    /// 命中条件（`SmartQuery` 表达式，如 `tag:Vtuber`、`grouping:AnimeSongs`）。
    pub query: String,
    /// 命中该条件时采用的路径模板（如 `Vtuber/{{field.vtubername}}/{{album}}/{{title}}`）。
    pub template: String,
}

/// 路径整理预览请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct OrganizePreviewRequest {
    /// 默认/兜底路径模板（不含文件扩展名，如 `{{album_artist}}/{{album}}/{{track_number}} - {{title}}`）。
    pub template: String,
    /// 可选有序条件路径规则：自上而下按首条命中的 `query` 采用对应模板，全未命中则回退主 `template`。
    #[serde(default)]
    pub rules: Vec<OrganizePathRule>,
    /// 可选限定源曲库根目录 ID。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 可选限定待整理歌曲 ID 列表。
    #[serde(default)]
    pub song_ids: Option<Vec<i64>>,
    /// 可选指定目标曲库根目录 ID（省略则原地保留在各曲所属根目录内）。
    #[serde(default)]
    pub target_root_id: Option<i64>,
    /// 重名冲突消歧策略（默认 `suffix`）。
    #[serde(default)]
    pub conflict_policy: OrganizeConflictPolicy,
    /// 是否在目标专辑目录缺失共享封面时顺手复制源目录的 `cover.jpg`/`folder.jpg`（默认 `false`）。
    #[serde(default)]
    pub copy_dir_cover: bool,
    /// 执行移动后是否清理源曲库根内彻底变空的目录（默认 `false`）。
    #[serde(default)]
    pub prune_empty_dirs: bool,
    /// 返回的预览明细条目上限（默认 5000；汇总计数始终统计全量）。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 路径整理预览汇总与 Diff 响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizePreviewResponse {
    /// 规范化后的模板字符串。
    pub template: String,
    /// 待执行计划的 SHA-256 校验摘要（供 `apply` 校验预览后未发生漂移）。
    pub plan_hash: String,
    /// 检查的歌曲总数。
    pub total_songs: usize,
    /// 计划移动/重命名的曲目数（含冲突改名）。
    pub will_move_count: usize,
    /// 其中因冲突自动追加编号的曲目数。
    pub conflict_renamed_count: usize,
    /// 已符合目标路径无需改动的曲目数。
    pub unchanged_count: usize,
    /// 因只读保护被阻断的曲目数。
    pub read_only_blocked_count: usize,
    /// 因冲突策略 `skip` 被跳过的曲目数。
    pub skipped_conflict_count: usize,
    /// 因源文件缺失被跳过的曲目数。
    pub skipped_missing_count: usize,
    /// 因未归属已注册曲库根被跳过的曲目数。
    pub skipped_no_root_count: usize,
    /// 联动处理的 Sidecar 文件总数（歌词 + 封面 + 可选目录封面复制）。
    pub sidecar_operations_count: usize,
    /// 当前是否被只读保护阻断（若为 `true`，`apply` 将返回 403）。
    pub blocked_by_read_only: bool,
    /// 明细列表是否因 `limit` 截断。
    pub truncated: bool,
    /// 逐条 Diff 预览清单。
    pub items: Vec<OrganizePreviewItem>,
}

/// 路径整理执行请求。
#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct OrganizeApplyRequest {
    /// 默认/兜底路径模板（需与预览一致）。
    pub template: String,
    /// 可选有序条件路径规则（需与预览一致）。
    #[serde(default)]
    pub rules: Vec<OrganizePathRule>,
    /// 可选限定源曲库根目录 ID。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 可选限定歌曲 ID 列表。
    #[serde(default)]
    pub song_ids: Option<Vec<i64>>,
    /// 可选指定目标曲库根目录 ID。
    #[serde(default)]
    pub target_root_id: Option<i64>,
    /// 重名冲突策略（默认 `suffix`）。
    #[serde(default)]
    pub conflict_policy: OrganizeConflictPolicy,
    /// 是否按需复制目录共享封面（默认 `false`）。
    #[serde(default)]
    pub copy_dir_cover: bool,
    /// 移动后是否清理源曲库根内彻底变空的目录（默认 `false`）。
    #[serde(default)]
    pub prune_empty_dirs: bool,
    /// 可选预览阶段返回的 `plan_hash`；传入时若与当前重算结果不一致将返回 409 提醒重新预览。
    #[serde(default)]
    pub expected_plan_hash: Option<String>,
}

/// 单首曲目执行失败明细。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizeApplyErrorItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 源路径。
    pub source_path: String,
    /// 目标路径。
    pub target_path: String,
    /// 失败原因。
    pub error: String,
}

/// 路径整理执行结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct OrganizeApplyResponse {
    /// 本次执行的计划摘要。
    pub plan_hash: String,
    /// 成功移动并更新 SQLite 的曲目数。
    pub moved_songs: usize,
    /// 成功移动或复制的 Sidecar 文件数。
    pub moved_sidecars: usize,
    /// 幂等跳过（已在目标路径）的曲目数。
    pub unchanged_songs: usize,
    /// 因冲突跳过或缺失跳过的曲目数。
    pub skipped_songs: usize,
    /// 失败并已自动回滚的曲目数。
    pub failed_songs: usize,
    /// 清理的空目录数量（仅 `prune_empty_dirs = true` 时非零）。
    pub pruned_empty_dirs: usize,
    /// 失败条目明细（单首失败已逆序回滚磁盘文件）。
    pub errors: Vec<OrganizeApplyErrorItem>,
}

/// 返回内置预设模板与可用变量说明，供 API/CLI/Web UI 共享单一真源。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `OrganizePresetsResponse`：预设模板与变量目录
pub fn list_organize_presets() -> OrganizePresetsResponse {
    OrganizePresetsResponse {
        presets: vec![
            OrganizeTemplatePreset {
                id: "album_classic".to_string(),
                label: "经典专辑目录".to_string(),
                template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
                description:
                    "按专辑艺人 / 专辑分目录，文件名带两位数曲目号，无曲目号时自动折叠分隔符。"
                        .to_string(),
            },
            OrganizeTemplatePreset {
                id: "keep_top_dir".to_string(),
                label: "保留顶层分类目录".to_string(),
                template: "{{top_dir}}/{{title}} - {{artist}}".to_string(),
                description: "保留现有顶层目录（如 AnimeSongs/、Vtuber/），统一规整内部文件名。"
                    .to_string(),
            },
            OrganizeTemplatePreset {
                id: "artist_album".to_string(),
                label: "艺人 / 专辑 / 歌名".to_string(),
                template: "{{artist}}/{{album}}/{{title}}".to_string(),
                description: "简洁三级目录结构，不含曲目号前缀。".to_string(),
            },
            OrganizeTemplatePreset {
                id: "artist_flat".to_string(),
                label: "按艺人平铺".to_string(),
                template: "{{artist}}/{{title}}".to_string(),
                description: "适合单曲为主的曲库，每位艺人一个文件夹。".to_string(),
            },
            OrganizeTemplatePreset {
                id: "flat_title_artist".to_string(),
                label: "单层 歌名 - 艺人".to_string(),
                template: "{{title}} - {{artist}}".to_string(),
                description: "单层平铺命名，适合车载 U 盘或临时精选目录。".to_string(),
            },
            OrganizeTemplatePreset {
                id: "grouping_hierarchy".to_string(),
                label: "按主分类 Grouping 归档".to_string(),
                template: "{{grouping}}/{{title}} - {{artist}}".to_string(),
                description: "按音频标准 Grouping 字段（支持多级如 Vtuber/AZKi）确定唯一物理目录。"
                    .to_string(),
            },
            OrganizeTemplatePreset {
                id: "playlist_group".to_string(),
                label: "按主歌单归类".to_string(),
                template: "{{playlist}}/{{title}} - {{artist}}".to_string(),
                description: "按歌曲归属的主歌单名建立一级目录，无歌单时归入 Unassigned。"
                    .to_string(),
            },
        ],
        variables: vec![
            OrganizeTemplateVariable {
                name: "album_artist".to_string(),
                token: "{{album_artist}}".to_string(),
                description: "专辑艺人（缺失时自动回退至 artist，再回退 Unknown Artist）"
                    .to_string(),
                example: "周杰伦".to_string(),
            },
            OrganizeTemplateVariable {
                name: "artist".to_string(),
                token: "{{artist}}".to_string(),
                description: "曲目艺人（缺失时回退 Unknown Artist）".to_string(),
                example: "AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "album".to_string(),
                token: "{{album}}".to_string(),
                description: "专辑名（缺失时回退 Unknown Album）".to_string(),
                example: "叶惠美".to_string(),
            },
            OrganizeTemplateVariable {
                name: "title".to_string(),
                token: "{{title}}".to_string(),
                description: "曲目标题（缺失时回退原文件名主干）".to_string(),
                example: "晴天".to_string(),
            },
            OrganizeTemplateVariable {
                name: "track_number".to_string(),
                token: "{{track_number}}".to_string(),
                description:
                    "曲目号（默认 2 位补零，可写 {{track_number:3}}；缺失时自动折叠相邻分隔符）"
                        .to_string(),
                example: "01".to_string(),
            },
            OrganizeTemplateVariable {
                name: "disc_number".to_string(),
                token: "{{disc_number}}".to_string(),
                description: "碟片号（可选写 {{disc_number:2}}；缺失时自动折叠相邻分隔符）"
                    .to_string(),
                example: "1".to_string(),
            },
            OrganizeTemplateVariable {
                name: "year".to_string(),
                token: "{{year}}".to_string(),
                description: "发行年份（缺失时自动折叠相邻分隔符）".to_string(),
                example: "2003".to_string(),
            },
            OrganizeTemplateVariable {
                name: "genre".to_string(),
                token: "{{genre}}".to_string(),
                description: "音乐流派（缺失时回退 Unknown Genre）".to_string(),
                example: "Electronic".to_string(),
            },
            OrganizeTemplateVariable {
                name: "format".to_string(),
                token: "{{format}}".to_string(),
                description: "音频格式小写（如 flac / mp3 / m4a）".to_string(),
                example: "flac".to_string(),
            },
            OrganizeTemplateVariable {
                name: "top_dir".to_string(),
                token: "{{top_dir}}".to_string(),
                description: "保留歌曲在所属根目录下的现有顶层目录（根目录直放时为空）".to_string(),
                example: "AnimeSongs".to_string(),
            },
            OrganizeTemplateVariable {
                name: "parent_dir".to_string(),
                token: "{{parent_dir}}".to_string(),
                description: "保留歌曲当前的父目录相对路径（支持多级目录）".to_string(),
                example: "Vtuber/AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "playlist".to_string(),
                token: "{{playlist}}".to_string(),
                description: "歌曲归属的主歌单名（多歌单取首个，无歌单回退 Unassigned）"
                    .to_string(),
                example: "AnimeSongs".to_string(),
            },
            OrganizeTemplateVariable {
                name: "grouping".to_string(),
                token: "{{grouping}}".to_string(),
                description: "主内容分组（标准 Grouping 帧，支持多级目录如 Vtuber/AZKi）"
                    .to_string(),
                example: "Vtuber/AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "language".to_string(),
                token: "{{language}}".to_string(),
                description: "歌词/音频语言（如 jp / zh / en；缺失时自动折叠分隔符）".to_string(),
                example: "jp".to_string(),
            },
            OrganizeTemplateVariable {
                name: "bpm".to_string(),
                token: "{{bpm}}".to_string(),
                description: "BPM 节拍速度（缺失时自动折叠分隔符）".to_string(),
                example: "158".to_string(),
            },
            OrganizeTemplateVariable {
                name: "tag".to_string(),
                token: "{{tag}}".to_string(),
                description: "歌曲首个自定义标签（支持多级如 Vtuber/AZKi，无标签时省略）"
                    .to_string(),
                example: "Vtuber/AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "field.<key>".to_string(),
                token: "{{field.vtubername}}".to_string(),
                description: "引用任意自定义 KV 灵活字段（将 vtubername 替换为实际键名）"
                    .to_string(),
                example: "AZKi".to_string(),
            },
        ],
    }
}

/// 模板变量枚举。
#[derive(Debug, Clone, PartialEq, Eq)]
enum TemplateVar {
    Artist,
    AlbumArtist,
    Album,
    Title,
    TrackNumber,
    DiscNumber,
    Year,
    Genre,
    Format,
    TopDir,
    ParentDir,
    Playlist,
    Grouping,
    Language,
    Bpm,
    Tag,
    CustomField(String),
}

impl TemplateVar {
    fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        if let Some(key) = lower.strip_prefix("field.") {
            let trimmed = key.trim();
            if !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Some(Self::CustomField(trimmed.to_string()));
            }
            return None;
        }
        match lower.as_str() {
            "artist" => Some(Self::Artist),
            "album_artist" | "albumartist" => Some(Self::AlbumArtist),
            "album" => Some(Self::Album),
            "title" => Some(Self::Title),
            "track_number" | "track" | "track_no" => Some(Self::TrackNumber),
            "disc_number" | "disc" | "disc_no" => Some(Self::DiscNumber),
            "year" => Some(Self::Year),
            "genre" => Some(Self::Genre),
            "format" => Some(Self::Format),
            "top_dir" => Some(Self::TopDir),
            "parent_dir" => Some(Self::ParentDir),
            "playlist" => Some(Self::Playlist),
            "grouping" => Some(Self::Grouping),
            "language" | "lang" => Some(Self::Language),
            "bpm" => Some(Self::Bpm),
            "tag" => Some(Self::Tag),
            _ => None,
        }
    }

    fn is_optional_collapsible(&self) -> bool {
        matches!(
            self,
            Self::TrackNumber
                | Self::DiscNumber
                | Self::Year
                | Self::Bpm
                | Self::Language
                | Self::TopDir
                | Self::ParentDir
                | Self::Grouping
                | Self::Tag
                | Self::CustomField(_)
        )
    }
}

/// 单个路径段内的模板片段。
#[derive(Debug, Clone, PartialEq, Eq)]
enum SegmentPart {
    Literal(String),
    Var {
        var: TemplateVar,
        width: Option<usize>,
    },
}

/// 解析完成后的路径模板（按 `/` 切分为有序段列表）。
#[derive(Debug, Clone)]
pub struct ParsedTemplate {
    /// 规范化后的原始模板文本。
    pub normalized: String,
    segments: Vec<Vec<SegmentPart>>,
}

/// 渲染模板所需的单曲上下文。
#[derive(Debug, Clone, Default)]
pub struct OrganizeTemplateContext {
    /// 曲目标题。
    pub title: String,
    /// 原音频文件名主干（兜底用）。
    pub original_stem: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑艺人名。
    pub album_artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 曲目号。
    pub track_no: Option<i64>,
    /// 碟片号。
    pub disc_no: Option<i64>,
    /// 发行年份。
    pub year: Option<i64>,
    /// 流派。
    pub genre: Option<String>,
    /// 音频扩展名（小写，不含 `.`）。
    pub format: String,
    /// 相对所属根目录的当前顶层目录。
    pub top_dir: Option<String>,
    /// 相对所属根目录的当前父目录路径（POSIX `/`）。
    pub parent_dir: Option<String>,
    /// 歌曲归属的主歌单名。
    pub playlist: Option<String>,
    /// 主内容分组（支持多级 `/` 路径，如 `Vtuber/AZKi`）。
    pub grouping: Option<String>,
    /// 歌词/音频语言。
    pub language: Option<String>,
    /// BPM 节拍速度。
    pub bpm: Option<i64>,
    /// 歌曲首个自定义标签（支持多级 `/` 路径）。
    pub primary_tag: Option<String>,
    /// 自定义 KV 灵活字段映射。
    pub custom_fields: BTreeMap<String, String>,
}

/// 渲染完成后的相对路径结果（已通过跨平台清洗与安全校验）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedRelativePath {
    /// 相对目录各段（不含文件名）。
    pub dirs: Vec<String>,
    /// 清洗后的文件名主干（不含扩展名）。
    pub file_stem: String,
    /// 保留的原文件扩展名（不含 `.`）。
    pub extension: String,
}

impl RenderedRelativePath {
    /// 拼接目标根目录得到绝对路径。
    pub fn to_target_path(&self, root: &Path, stem_override: Option<&str>) -> PathBuf {
        let mut out = root.to_path_buf();
        for dir in &self.dirs {
            out.push(dir);
        }
        let stem = stem_override.unwrap_or(&self.file_stem);
        if self.extension.is_empty() {
            out.push(stem);
        } else {
            out.push(format!("{stem}.{}", self.extension));
        }
        out
    }

    /// 拼装 POSIX `/` 相对路径文本。
    pub fn to_relative_string(&self, stem_override: Option<&str>) -> String {
        let stem = stem_override.unwrap_or(&self.file_stem);
        let file = if self.extension.is_empty() {
            stem.to_string()
        } else {
            format!("{stem}.{}", self.extension)
        };
        if self.dirs.is_empty() {
            file
        } else {
            format!("{}/{file}", self.dirs.join("/"))
        }
    }
}

/// 解析并校验路径整理模板字符串。
///
/// 约束：
/// - 模板不能为空，且不允许以 `/` 或 `\` 开头（仅允许相对目标根目录的路径）；
/// - `{{...}}` 必须成对闭合且全部为受支持变量名；
/// - 禁止包含 `..` 目录段。
///
/// # 参数
/// - `raw`：原始模板字符串
///
/// # 返回值
/// - `MeloResult<ParsedTemplate>`：已校验的模板对象
pub fn parse_organize_template(raw: &str) -> MeloResult<ParsedTemplate> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MeloError::Message(
            "invalid_template: template must not be empty".to_string(),
        ));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(MeloError::Message(
            "invalid_template: template must be a relative path".to_string(),
        ));
    }

    let normalized = trimmed.replace('\\', "/");
    let raw_segments: Vec<&str> = normalized.split('/').collect();
    let mut segments = Vec::with_capacity(raw_segments.len());

    for seg in raw_segments {
        let seg_trimmed = seg.trim();
        if seg_trimmed.is_empty() {
            return Err(MeloError::Message(
                "invalid_template: empty path segment".to_string(),
            ));
        }
        if seg_trimmed == "." || seg_trimmed == ".." {
            return Err(MeloError::Message(
                "invalid_template: relative traversal segments are forbidden".to_string(),
            ));
        }
        segments.push(parse_segment_parts(seg_trimmed)?);
    }

    Ok(ParsedTemplate {
        normalized,
        segments,
    })
}

/// 解析单段路径中的字面量与 `{{var[:width]}}` 占位符。
fn parse_segment_parts(segment: &str) -> MeloResult<Vec<SegmentPart>> {
    let mut parts = Vec::new();
    let mut rest = segment;

    while !rest.is_empty() {
        if let Some(open_idx) = rest.find("{{") {
            if open_idx > 0 {
                let lit = &rest[..open_idx];
                if lit.contains("}}") {
                    return Err(MeloError::Message(
                        "invalid_template: unmatched closing braces".to_string(),
                    ));
                }
                parts.push(SegmentPart::Literal(lit.to_string()));
            }
            let after_open = &rest[open_idx + 2..];
            let Some(close_idx) = after_open.find("}}") else {
                return Err(MeloError::Message(
                    "invalid_template: unclosed placeholder".to_string(),
                ));
            };
            let expr = after_open[..close_idx].trim();
            if expr.is_empty() {
                return Err(MeloError::Message(
                    "invalid_template: empty placeholder".to_string(),
                ));
            }
            let (var_name, width) = if let Some((name, width_str)) = expr.split_once(':') {
                let parsed = width_str.trim().parse::<usize>().map_err(|_| {
                    MeloError::Message(format!(
                        "invalid_template: invalid width specifier `{width_str}`"
                    ))
                })?;
                if parsed == 0 || parsed > 8 {
                    return Err(MeloError::Message(
                        "invalid_template: width specifier must be within 1..=8".to_string(),
                    ));
                }
                (name, Some(parsed))
            } else {
                (expr, None)
            };

            let Some(var) = TemplateVar::parse(var_name) else {
                return Err(MeloError::Message(format!(
                    "invalid_template: unknown variable `{var_name}`"
                )));
            };
            if width.is_some() && !matches!(var, TemplateVar::TrackNumber | TemplateVar::DiscNumber)
            {
                return Err(MeloError::Message(format!(
                    "invalid_template: width specifier is only supported for track_number/disc_number, got `{var_name}`"
                )));
            }
            parts.push(SegmentPart::Var { var, width });
            rest = &after_open[close_idx + 2..];
        } else {
            if rest.contains("}}") {
                return Err(MeloError::Message(
                    "invalid_template: unmatched closing braces".to_string(),
                ));
            }
            parts.push(SegmentPart::Literal(rest.to_string()));
            break;
        }
    }

    Ok(parts)
}

/// 将单个路径段清洗为跨平台（Linux / macOS / Windows / SMB）安全的文件名或目录名。
///
/// 清洗规则对齐跨平台限制与真实曲库实践：
/// - 替换 `/ \ : * ? " < > |` 与控制字符为 `_`；
/// - 折叠多余空白并修剪首尾空白；
/// - 将前导 `.` 与 `-` 及尾部 `.` 清洗掉（避免隐藏文件、CLI 参数歧义及 Windows 非法尾点）；
/// - 规避 Windows 保留设备名（`CON`、`NUL`、`COM1` 等）；
/// - 保留中日韩等 Unicode 原文，按 UTF-8 字符边界安全截断至 180 字节以内。
///
/// # 参数
/// - `raw`：原始段文本
///
/// # 返回值
/// - `String`：清洗后的安全路径段（可能为空，由调用方按语义回退或省略）
pub fn sanitize_path_segment(raw: &str) -> String {
    let mut mapped = String::with_capacity(raw.len());
    let mut prev_space = false;

    for ch in raw.chars() {
        let replaced = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if replaced == ' ' {
            if !prev_space {
                mapped.push(' ');
                prev_space = true;
            }
        } else {
            mapped.push(replaced);
            prev_space = false;
        }
    }

    let mut cleaned = mapped.trim().to_string();

    // 去除前导 `.` 或 `-`（避免 Linux 隐藏文件与命令行 `-` 前缀歧义），以及尾部 `.` 与空白
    while cleaned.starts_with('.') || cleaned.starts_with('-') {
        cleaned.remove(0);
        cleaned = cleaned.trim_start().to_string();
    }
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }

    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return String::new();
    }

    // 规避 Windows 保留设备名（忽略大小写及后续点号）
    let stem_upper = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&stem_upper.as_str()) {
        cleaned.push('_');
    }

    truncate_utf8_bytes(&cleaned, MAX_SEGMENT_BYTES)
}

/// 按 UTF-8 字符边界截断字符串，并再次修剪可能暴露出来的尾部空格或点号。
fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    let mut out = s[..end].trim_end_matches([' ', '.']).to_string();
    if out.is_empty() {
        out = "_".to_string();
    }
    out
}

/// 去除单段中围绕空可选变量（如缺失的 `track_number`、`year`）产生的孤立括号与冗余分隔符。
fn render_segment_parts(parts: &[SegmentPart], ctx: &OrganizeTemplateContext) -> String {
    #[derive(Clone)]
    struct Token {
        text: String,
        is_literal: bool,
        empty_optional: bool,
    }

    let mut tokens: Vec<Token> = Vec::with_capacity(parts.len());
    for part in parts {
        match part {
            SegmentPart::Literal(lit) => tokens.push(Token {
                text: lit.clone(),
                is_literal: true,
                empty_optional: false,
            }),
            SegmentPart::Var { var, width } => {
                let rendered = resolve_var(var, *width, ctx);
                match rendered {
                    Some(val) if !val.trim().is_empty() => tokens.push(Token {
                        text: val,
                        is_literal: false,
                        empty_optional: false,
                    }),
                    _ => tokens.push(Token {
                        text: String::new(),
                        is_literal: false,
                        empty_optional: var.is_optional_collapsible(),
                    }),
                }
            }
        }
    }

    // 针对每一个空的“可选变量”，折叠其成对空括号与相邻连接分隔符
    let len = tokens.len();
    for i in 0..len {
        if !tokens[i].empty_optional {
            continue;
        }
        // 1. 若前后构成成对空括号（如 `[{{year}}]`、`({{year}})`），剥离括号
        if i > 0 && i + 1 < len && tokens[i - 1].is_literal && tokens[i + 1].is_literal {
            let prev_trimmed = tokens[i - 1].text.trim_end();
            let next_trimmed = tokens[i + 1].text.trim_start();
            let pair_match = (prev_trimmed.ends_with('[') && next_trimmed.starts_with(']'))
                || (prev_trimmed.ends_with('(') && next_trimmed.starts_with(')'))
                || (prev_trimmed.ends_with('【') && next_trimmed.starts_with('】'));
            if pair_match {
                let new_prev = prev_trimmed
                    .chars()
                    .take(prev_trimmed.chars().count().saturating_sub(1))
                    .collect::<String>();
                let new_next = next_trimmed.chars().skip(1).collect::<String>();
                tokens[i - 1].text = new_prev.trim_end().to_string();
                tokens[i + 1].text = new_next.trim_start().to_string();
                continue;
            }
        }

        // 2. 若前面没有有效非空值，则清理后面紧邻的连接符（如 `{{track_number}} - {{title}}` -> `{{title}}`）
        let has_prev_value = tokens[..i]
            .iter()
            .any(|t| !t.empty_optional && !t.text.trim().is_empty());
        let has_next_value = tokens[i + 1..]
            .iter()
            .any(|t| !t.empty_optional && !t.text.trim().is_empty());

        if !has_prev_value && i + 1 < len && tokens[i + 1].is_literal {
            tokens[i + 1].text = strip_leading_connector(&tokens[i + 1].text);
        } else if i > 0
            && tokens[i - 1].is_literal
            && (!has_next_value || (i + 1 < len && tokens[i + 1].is_literal))
        {
            tokens[i - 1].text = strip_trailing_connector(&tokens[i - 1].text);
        }
    }

    let combined: String = tokens.into_iter().map(|t| t.text).collect();
    sanitize_path_segment(&combined)
}

/// 剥离前导连接符（如 `" - "`、`". "`、`"-"`、`"_"`）。
fn strip_leading_connector(raw: &str) -> String {
    let mut s = raw.trim_start();
    while let Some(rest) = s
        .strip_prefix('-')
        .or_else(|| s.strip_prefix('–'))
        .or_else(|| s.strip_prefix('.'))
        .or_else(|| s.strip_prefix('_'))
    {
        s = rest.trim_start();
    }
    s.to_string()
}

/// 剥离尾部连接符（如 `" - "`、`"-"`、`"_"`）。
fn strip_trailing_connector(raw: &str) -> String {
    let mut s = raw.trim_end();
    while let Some(rest) = s
        .strip_suffix('-')
        .or_else(|| s.strip_suffix('–'))
        .or_else(|| s.strip_suffix('.'))
        .or_else(|| s.strip_suffix('_'))
    {
        s = rest.trim_end();
    }
    s.to_string()
}

/// 解析单个模板变量在给定歌曲上下文下的渲染值。
fn resolve_var(
    var: &TemplateVar,
    width: Option<usize>,
    ctx: &OrganizeTemplateContext,
) -> Option<String> {
    match var {
        TemplateVar::Artist => Some(
            ctx.artist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unknown Artist")
                .to_string(),
        ),
        TemplateVar::AlbumArtist => Some(
            ctx.album_artist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    ctx.artist
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("Unknown Artist")
                .to_string(),
        ),
        TemplateVar::Album => Some(
            ctx.album
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unknown Album")
                .to_string(),
        ),
        TemplateVar::Title => {
            let trimmed = ctx.title.trim();
            if !trimmed.is_empty() {
                Some(trimmed.to_string())
            } else if !ctx.original_stem.trim().is_empty() {
                Some(ctx.original_stem.trim().to_string())
            } else {
                Some("Untitled".to_string())
            }
        }
        TemplateVar::TrackNumber => ctx.track_no.filter(|&n| n > 0).map(|n| {
            let w = width.unwrap_or(2);
            format!("{n:0>w$}")
        }),
        TemplateVar::DiscNumber => ctx.disc_no.filter(|&n| n > 0).map(|n| match width {
            Some(w) => format!("{n:0>w$}"),
            None => n.to_string(),
        }),
        TemplateVar::Year => ctx.year.filter(|&y| y > 0).map(|y| y.to_string()),
        TemplateVar::Genre => Some(
            ctx.genre
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unknown Genre")
                .to_string(),
        ),
        TemplateVar::Format => {
            let fmt = ctx.format.trim().to_ascii_lowercase();
            if fmt.is_empty() {
                Some("audio".to_string())
            } else {
                Some(fmt)
            }
        }
        TemplateVar::TopDir => ctx
            .top_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::ParentDir => ctx
            .parent_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::Playlist => Some(
            ctx.playlist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unassigned")
                .to_string(),
        ),
        TemplateVar::Grouping => ctx
            .grouping
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::Language => ctx
            .language
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::Bpm => ctx.bpm.filter(|&b| b > 0).map(|b| b.to_string()),
        TemplateVar::Tag => ctx
            .primary_tag
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::CustomField(key) => ctx
            .custom_fields
            .get(key)
            .map(|v| v.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

/// 将已解析模板渲染为目标相对路径（自动保留原扩展名并清洗所有路径段）。
///
/// # 参数
/// - `template`：已解析的模板
/// - `ctx`：单曲渲染上下文
/// - `original_extension`：原始音频文件扩展名（不含 `.`，保留原有大小写）
///
/// # 返回值
/// - `RenderedRelativePath`：清洗后的目录段与文件名主干
pub fn render_relative_path(
    template: &ParsedTemplate,
    ctx: &OrganizeTemplateContext,
    original_extension: &str,
) -> RenderedRelativePath {
    let mut dirs = Vec::new();
    let total = template.segments.len();

    for (idx, parts) in template.segments.iter().enumerate() {
        let is_last = idx + 1 == total;
        if !is_last {
            // 若该目录段恰好是纯层级变量（`parent_dir` / `grouping` / `tag`），拆分为多级子目录并逐段清洗
            if parts.len() == 1
                && let SegmentPart::Var { var, .. } = &parts[0]
            {
                let multi_level_value = match var {
                    TemplateVar::ParentDir => ctx.parent_dir.as_deref(),
                    TemplateVar::Grouping => ctx.grouping.as_deref(),
                    TemplateVar::Tag => ctx.primary_tag.as_deref(),
                    _ => None,
                };
                if matches!(
                    var,
                    TemplateVar::ParentDir | TemplateVar::Grouping | TemplateVar::Tag
                ) {
                    if let Some(raw_path) = multi_level_value {
                        for sub in raw_path.replace('\\', "/").split('/') {
                            let cleaned = sanitize_path_segment(sub);
                            if !cleaned.is_empty() {
                                dirs.push(cleaned);
                            }
                        }
                    }
                    continue;
                }
            }
            let rendered = render_segment_parts(parts, ctx);
            if !rendered.is_empty() {
                dirs.push(rendered);
            }
        } else {
            let mut stem = render_segment_parts(parts, ctx);
            if stem.is_empty() {
                stem = sanitize_path_segment(&ctx.original_stem);
            }
            if stem.is_empty() {
                stem = "Untitled".to_string();
            }
            return RenderedRelativePath {
                dirs,
                file_stem: stem,
                extension: original_extension.to_string(),
            };
        }
    }

    RenderedRelativePath {
        dirs,
        file_stem: "Untitled".to_string(),
        extension: original_extension.to_string(),
    }
}

/// 从 POSIX 相对路径中提取 `(top_dir, parent_dir)`。
fn extract_dir_context(relative_path: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(rel) = relative_path else {
        return (None, None);
    };
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 1 {
        return (None, None);
    }
    let dir_parts = &parts[..parts.len() - 1];
    let top_dir = Some(dir_parts[0].to_string());
    let parent_dir = Some(dir_parts.join("/"));
    (top_dir, parent_dir)
}

/// 发现与音频文件同目录下、与该单曲主干名匹配的全部 Sidecar（歌词与单曲专属封面）。
///
/// 保护规则：
/// - 跳过符号链接与暂存文件；
/// - 若目录中存在多首音频文件，且某张图片属于目录共享封面命名（如 `cover.jpg`、`folder.png`），
///   绝不将其视作单曲专属 Sidecar 移走，避免破坏同目录其余曲目的封面引用。
///
/// # 参数
/// - `audio_path`：源音频绝对路径
///
/// # 返回值
/// - `Vec<(OrganizeSidecarAction, PathBuf, String)>`：按路径排序的 `(操作类型, 源路径, 原扩展名)`
pub fn discover_track_sidecars(audio_path: &Path) -> Vec<(OrganizeSidecarAction, PathBuf, String)> {
    let Some(dir) = audio_path.parent() else {
        return Vec::new();
    };
    let Some(audio_stem) = audio_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let audio_stem_lower = audio_stem.to_lowercase();

    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut regular_files = Vec::new();
    let mut other_audio_count = 0usize;

    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let path = entry.path();
        if path == audio_path {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.contains(".melo-tmp") || name.contains(".melo-org-") {
            continue;
        }
        let Some(ext_orig) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        let ext_lower = ext_orig.to_ascii_lowercase();
        if AUDIO_EXTENSIONS.contains(&ext_lower.as_str()) {
            other_audio_count += 1;
            continue;
        }
        let Some(lower_stem) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_lowercase)
        else {
            continue;
        };
        regular_files.push((path, lower_stem, ext_orig, ext_lower));
    }

    let mut out = Vec::new();
    for (path, lower_stem, ext_orig, ext_lower) in regular_files {
        if lower_stem != audio_stem_lower {
            continue;
        }
        if SIDECAR_LYRICS_EXTENSIONS.contains(&ext_lower.as_str()) {
            out.push((OrganizeSidecarAction::MoveLyrics, path, ext_orig));
        } else if SIDECAR_COVER_EXTENSIONS.contains(&ext_lower.as_str()) {
            // 目录存在其他音频且文件名为目录级共享封面名时，严禁按单曲移走
            if other_audio_count > 0 && SIDECAR_DIR_COVER_NAMES.contains(&lower_stem.as_str()) {
                continue;
            }
            out.push((OrganizeSidecarAction::MoveCover, path, ext_orig));
        }
    }

    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

/// 内部规划用的单曲数据库记录。
struct SongOrganizeRow {
    id: i64,
    path: String,
    relative_path: Option<String>,
    root_id: Option<i64>,
    title: String,
    artist: Option<String>,
    album_artist: Option<String>,
    album: Option<String>,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    year: Option<i64>,
    genre: Option<String>,
    format: Option<String>,
    grouping: Option<String>,
    language: Option<String>,
    bpm: Option<i64>,
    lyrics_source_path: Option<String>,
    playlist: Option<String>,
    multi_playlist_count: usize,
    primary_tag: Option<String>,
    custom_fields: BTreeMap<String, String>,
}

/// 单首曲目内部执行计划。
struct PlannedSongMove {
    preview: OrganizePreviewItem,
    source_root_path: Option<PathBuf>,
    lyrics_source_path: Option<String>,
}

/// 完整的内部整理计划（预览与执行共用同一计算路径，确保预览与执行 100% 一致）。
struct ComputedOrganizePlan {
    template: String,
    plan_hash: String,
    total_songs: usize,
    will_move_count: usize,
    conflict_renamed_count: usize,
    unchanged_count: usize,
    read_only_blocked_count: usize,
    skipped_conflict_count: usize,
    skipped_missing_count: usize,
    skipped_no_root_count: usize,
    sidecar_operations_count: usize,
    blocked_by_read_only: bool,
    entries: Vec<PlannedSongMove>,
}

/// 加载待整理曲目列表及其归属歌单信息。
async fn load_organize_songs(
    settings: &Settings,
    root_id: Option<i64>,
    song_ids: Option<&[i64]>,
) -> MeloResult<Vec<SongOrganizeRow>> {
    let pool = connect(settings).await?;

    let rows = sqlx::query(
        "SELECT
            s.id,
            s.path,
            s.relative_path,
            s.root_id,
            s.title,
            ar.name AS artist_name,
            al.title AS album_title,
            COALESCE(s.year, al.year) AS effective_year,
            aar.name AS album_artist_name,
            s.track_no,
            s.disc_no,
            s.genre,
            s.format,
            s.grouping,
            s.language,
            s.bpm,
            s.lyrics_source_path
         FROM songs s
         LEFT JOIN artists ar ON ar.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN artists aar ON aar.id = al.album_artist_id
         ORDER BY s.id ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let song_id_filter: Option<HashSet<i64>> = song_ids
        .filter(|ids| !ids.is_empty())
        .map(|ids| ids.iter().copied().collect());

    // 查询每首歌归属的可见静态/智能歌单（按名称排序保证确定性）
    let playlist_rows = sqlx::query(
        "SELECT pe.song_id, p.name
         FROM playlist_entries pe
         INNER JOIN playlists p ON p.id = pe.playlist_id
         WHERE p.visible = 1
         ORDER BY p.name ASC, pe.song_id ASC",
    )
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut song_playlists: HashMap<i64, Vec<String>> = HashMap::new();
    for prow in playlist_rows {
        let sid: i64 = prow
            .try_get("song_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let name: String = prow
            .try_get("name")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let list = song_playlists.entry(sid).or_default();
        if !list.contains(&name) {
            list.push(name);
        }
    }

    // 批量预加载歌曲自定义标签与自定义 KV 字段（供 {{tag}} 与 {{field.<key>}} 模板变量使用）
    let mut candidate_ids = Vec::new();
    for row in &rows {
        let id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(filter) = &song_id_filter
            && !filter.contains(&id)
        {
            continue;
        }
        let song_root_id: Option<i64> = row
            .try_get("root_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(expected_root) = root_id
            && song_root_id != Some(expected_root)
        {
            continue;
        }
        candidate_ids.push(id);
    }
    let mut song_tags_map =
        crate::domain::library::tags::load_song_tags_map(settings, &candidate_ids).await?;
    let mut song_fields_map =
        crate::domain::library::tags::load_song_custom_fields_map(settings, &candidate_ids).await?;

    let mut out = Vec::new();
    for row in rows {
        let id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(filter) = &song_id_filter
            && !filter.contains(&id)
        {
            continue;
        }
        let song_root_id: Option<i64> = row
            .try_get("root_id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        if let Some(expected_root) = root_id
            && song_root_id != Some(expected_root)
        {
            continue;
        }
        let playlists = song_playlists.remove(&id).unwrap_or_default();
        let multi_playlist_count = playlists.len();
        let primary_playlist = playlists.into_iter().next();
        let primary_tag = song_tags_map.remove(&id).and_then(|v| v.into_iter().next());
        let custom_fields = song_fields_map.remove(&id).unwrap_or_default();

        out.push(SongOrganizeRow {
            id,
            path: row
                .try_get("path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            relative_path: row
                .try_get("relative_path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            root_id: song_root_id,
            title: row
                .try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            artist: row
                .try_get("artist_name")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            album_artist: row
                .try_get("album_artist_name")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            album: row
                .try_get("album_title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            track_no: row
                .try_get("track_no")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            disc_no: row
                .try_get("disc_no")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            year: row
                .try_get("effective_year")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            genre: row
                .try_get("genre")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            format: row
                .try_get("format")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            grouping: row
                .try_get("grouping")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            language: row
                .try_get("language")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            bpm: row
                .try_get("bpm")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            lyrics_source_path: row
                .try_get("lyrics_source_path")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            playlist: primary_playlist,
            multi_playlist_count,
            primary_tag,
            custom_fields,
        });
    }

    Ok(out)
}

/// 按 ID 或路径最长前缀解析歌曲所属的已注册曲库根目录。
fn resolve_song_root<'a>(
    song: &SongOrganizeRow,
    roots: &'a [LibraryRootRecord],
) -> Option<&'a LibraryRootRecord> {
    if let Some(rid) = song.root_id
        && let Some(found) = roots.iter().find(|r| r.id == rid)
    {
        return Some(found);
    }
    let song_path = Path::new(&song.path);
    let mut best: Option<(&LibraryRootRecord, usize)> = None;
    for root in roots {
        let root_path = Path::new(&root.path);
        if song_path.starts_with(root_path) {
            let score = root.path.len();
            if best.is_none_or(|(_, best_score)| score > best_score) {
                best = Some((root, score));
            }
        }
    }
    best.map(|(r, _)| r)
}

/// 路径比较键（小写折叠，避免跨平台/SMB 大小写冲突）。
fn fold_path_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// 检查目标目录是否已经存在目录共享封面（`cover/folder/front/album/art`）。
fn dir_has_shared_cover(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(ext) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        else {
            continue;
        };
        if !SIDECAR_COVER_EXTENSIONS.contains(&ext.as_str()) {
            continue;
        }
        let Some(stem) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_lowercase())
        else {
            continue;
        };
        if SIDECAR_DIR_COVER_NAMES.contains(&stem.as_str()) {
            return true;
        }
    }
    false
}

/// 计算完整整理计划（纯只读操作，供 `preview` 与 `apply` 共享）。
#[allow(clippy::too_many_arguments)]
async fn compute_organize_plan(
    settings: &Settings,
    template_raw: &str,
    rules: &[OrganizePathRule],
    root_id: Option<i64>,
    song_ids: Option<&[i64]>,
    target_root_id: Option<i64>,
    conflict_policy: OrganizeConflictPolicy,
    copy_dir_cover: bool,
) -> MeloResult<ComputedOrganizePlan> {
    let parsed = parse_organize_template(template_raw)?;

    // 预解析并评估有序条件路径规则（按首条命中决定物理目录落点）
    let mut compiled_rules: Vec<(usize, String, ParsedTemplate, HashSet<i64>)> =
        Vec::with_capacity(rules.len());
    if !rules.is_empty() {
        let pool = connect(settings).await?;
        for (idx, rule) in rules.iter().enumerate() {
            let rule_tpl = parse_organize_template(&rule.template)?;
            let smart =
                crate::domain::playlist::query::SmartQuery::parse(&rule.query).map_err(|e| {
                    MeloError::Message(format!(
                        "invalid_template: rule #{} query error: {e}",
                        idx + 1
                    ))
                })?;
            let (where_sql, params) = crate::domain::library::query::build_song_search_sql(&smart);
            let sql = format!(
                "SELECT songs.id FROM songs LEFT JOIN artists ON artists.id = songs.artist_id \
                 LEFT JOIN albums ON albums.id = songs.album_id WHERE {where_sql}"
            );
            let mut stmt = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql));
            for p in params {
                stmt = stmt.bind(p);
            }
            let matched: HashSet<i64> = stmt
                .fetch_all(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?
                .into_iter()
                .collect();
            compiled_rules.push((idx + 1, rule.query.trim().to_string(), rule_tpl, matched));
        }
    }

    let repo = LibraryRepository::new(settings.clone());
    let roots = repo.list_library_roots().await?;

    let explicit_target_root: Option<&LibraryRootRecord> = if let Some(tid) = target_root_id {
        let Some(found) = roots.iter().find(|r| r.id == tid) else {
            return Err(MeloError::Message(format!("library_root_not_found:{tid}")));
        };
        Some(found)
    } else {
        None
    };

    if let Some(rid) = root_id
        && !roots.iter().any(|r| r.id == rid)
    {
        return Err(MeloError::Message(format!("library_root_not_found:{rid}")));
    }

    let songs = load_organize_songs(settings, root_id, song_ids).await?;

    // 第一阶段：收集每首曲目的源/目标根、原始渲染路径、存在性与只读保护状态
    struct DraftEntry {
        song: SongOrganizeRow,
        source_path: PathBuf,
        source_root: Option<LibraryRootRecord>,
        target_root: Option<LibraryRootRecord>,
        source_relative: String,
        rendered: Option<RenderedRelativePath>,
        initial_status: Option<OrganizeItemStatus>,
        reason: Option<String>,
        sidecars: Vec<(OrganizeSidecarAction, PathBuf, String)>,
        dir_cover_source: Option<PathBuf>,
    }

    let mut drafts = Vec::with_capacity(songs.len());
    let mut movable_source_keys: HashSet<String> = HashSet::new();
    let mut occupied_exact: HashSet<PathBuf> = HashSet::new();
    let mut occupied_lower: HashSet<String> = HashSet::new();

    // 若指定了目标根目录，先校验目标根本身是否只读（复用于阻断判定）
    let target_root_ro = if let Some(tr) = explicit_target_root {
        repo.resolve_path_read_only(Path::new(&tr.path)).await?
    } else {
        false
    };

    for song in songs {
        let source_path = PathBuf::from(&song.path);
        let source_root = resolve_song_root(&song, &roots).cloned();
        let target_root = explicit_target_root
            .cloned()
            .or_else(|| source_root.clone());

        let source_relative = song.relative_path.clone().unwrap_or_else(|| {
            source_root
                .as_ref()
                .and_then(|r| {
                    LibraryRepository::compute_relative_path(Path::new(&r.path), &source_path)
                })
                .unwrap_or_else(|| song.path.clone())
        });

        let Some(troot) = target_root.clone() else {
            occupied_exact.insert(source_path.clone());
            occupied_lower.insert(fold_path_key(&source_path));
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: None,
                source_relative,
                rendered: None,
                initial_status: Some(OrganizeItemStatus::SkippedNoRoot),
                reason: Some("歌曲未归属任何已注册曲库根目录，请指定目标根目录".to_string()),
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        };

        if !source_path.is_file() {
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: Some(troot),
                source_relative,
                rendered: None,
                initial_status: Some(OrganizeItemStatus::SkippedMissing),
                reason: Some("磁盘源音频文件不存在，无法移动".to_string()),
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        }

        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_string();
        let orig_stem = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let (top_dir, parent_dir) = extract_dir_context(Some(&source_relative));
        let ctx = OrganizeTemplateContext {
            title: song.title.clone(),
            original_stem: orig_stem,
            artist: song.artist.clone(),
            album_artist: song.album_artist.clone(),
            album: song.album.clone(),
            track_no: song.track_no,
            disc_no: song.disc_no,
            year: song.year,
            genre: song.genre.clone(),
            format: song
                .format
                .clone()
                .filter(|f| !f.trim().is_empty())
                .unwrap_or_else(|| ext.to_ascii_lowercase()),
            top_dir,
            parent_dir,
            playlist: song.playlist.clone(),
            grouping: song.grouping.clone(),
            language: song.language.clone(),
            bpm: song.bpm,
            primary_tag: song.primary_tag.clone(),
            custom_fields: song.custom_fields.clone(),
        };

        let matched_rule = compiled_rules
            .iter()
            .find(|(_, _, _, ids)| ids.contains(&song.id));
        let active_tpl = matched_rule.map(|(_, _, tpl, _)| tpl).unwrap_or(&parsed);
        let rule_hint = matched_rule.map(|(no, q, _, _)| format!("命中条件规则 #{no}（{q}）"));

        let rendered = render_relative_path(active_tpl, &ctx, &ext);
        let desired_target = rendered.to_target_path(Path::new(&troot.path), None);

        // 幂等判定：路径完全一致时直接 unchanged（即使只读也无需移动）
        if desired_target == source_path {
            occupied_exact.insert(source_path.clone());
            occupied_lower.insert(fold_path_key(&source_path));
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: Some(troot),
                source_relative,
                rendered: Some(rendered),
                initial_status: Some(OrganizeItemStatus::Unchanged),
                reason: None,
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        }

        // 只读双重校验：源路径或目标路径任一受只读保护则阻断
        let src_ro = repo.resolve_path_read_only(&source_path).await?;
        let dst_ro = if target_root_ro {
            true
        } else {
            repo.resolve_path_read_only(&desired_target).await?
        };
        if src_ro || dst_ro {
            occupied_exact.insert(source_path.clone());
            occupied_lower.insert(fold_path_key(&source_path));
            let reason = if src_ro && dst_ro {
                "源目录与目标目录均处于只读保护状态，请先在「目录与后台扫描」解锁写回"
            } else if src_ro {
                "源目录处于只读保护状态，请先在「目录与后台扫描」解锁写回"
            } else {
                "目标目录处于只读保护状态，请先在「目录与后台扫描」解锁写回"
            };
            drafts.push(DraftEntry {
                song,
                source_path,
                source_root,
                target_root: Some(troot),
                source_relative,
                rendered: Some(rendered),
                initial_status: Some(OrganizeItemStatus::SkippedReadOnly),
                reason: Some(reason.to_string()),
                sidecars: Vec::new(),
                dir_cover_source: None,
            });
            continue;
        }

        let sidecars = discover_track_sidecars(&source_path);
        let dir_cover_source = if copy_dir_cover {
            find_cover_match(&source_path)
                .filter(|m| m.scope == SidecarCoverScope::Directory)
                .map(|m| m.path)
        } else {
            None
        };

        movable_source_keys.insert(fold_path_key(&source_path));
        for (_, sc_path, _) in &sidecars {
            movable_source_keys.insert(fold_path_key(sc_path));
        }

        let multi_hint =
            if song.multi_playlist_count > 1 && active_tpl.normalized.contains("playlist") {
                Some(format!(
                    "该曲属于 {} 个歌单，已按主歌单「{}」规划",
                    song.multi_playlist_count,
                    song.playlist.as_deref().unwrap_or("Unassigned")
                ))
            } else {
                None
            };
        let combined_hint = match (rule_hint, multi_hint) {
            (Some(a), Some(b)) => Some(format!("{a}；{b}")),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        drafts.push(DraftEntry {
            song,
            source_path,
            source_root,
            target_root: Some(troot),
            source_relative,
            rendered: Some(rendered),
            initial_status: None,
            reason: combined_hint,
            sidecars,
            dir_cover_source,
        });
    }

    // 第二阶段：确定性分配最终目标路径并做冲突消歧与 Sidecar 目标计算
    let mut entries = Vec::with_capacity(drafts.len());
    let mut planned_dir_cover_dirs: HashSet<PathBuf> = HashSet::new();
    let mut will_move_count = 0usize;
    let mut conflict_renamed_count = 0usize;
    let mut unchanged_count = 0usize;
    let mut read_only_blocked_count = 0usize;
    let mut skipped_conflict_count = 0usize;
    let mut skipped_missing_count = 0usize;
    let mut skipped_no_root_count = 0usize;
    let mut sidecar_operations_count = 0usize;

    for draft in drafts {
        if let Some(fixed_status) = draft.initial_status {
            match fixed_status {
                OrganizeItemStatus::Unchanged => unchanged_count += 1,
                OrganizeItemStatus::SkippedReadOnly => read_only_blocked_count += 1,
                OrganizeItemStatus::SkippedMissing => skipped_missing_count += 1,
                OrganizeItemStatus::SkippedNoRoot => skipped_no_root_count += 1,
                _ => {}
            }
            let (target_path, target_relative) = match (&draft.target_root, &draft.rendered) {
                (Some(troot), Some(rendered)) => (
                    rendered
                        .to_target_path(Path::new(&troot.path), None)
                        .to_string_lossy()
                        .into_owned(),
                    rendered.to_relative_string(None),
                ),
                _ => (draft.song.path.clone(), draft.source_relative.clone()),
            };
            entries.push(PlannedSongMove {
                preview: OrganizePreviewItem {
                    song_id: draft.song.id,
                    title: draft.song.title,
                    artist: draft.song.artist,
                    album: draft.song.album,
                    source_path: draft.song.path,
                    target_path,
                    source_relative: draft.source_relative,
                    target_relative,
                    source_root_id: draft.source_root.as_ref().map(|r| r.id),
                    target_root_id: draft.target_root.as_ref().map(|r| r.id),
                    status: fixed_status,
                    reason: draft.reason,
                    sidecars: Vec::new(),
                },
                source_root_path: draft.source_root.map(|r| PathBuf::from(r.path)),
                lyrics_source_path: draft.song.lyrics_source_path,
            });
            continue;
        }

        let troot = draft
            .target_root
            .expect("movable entry must have target root");
        let rendered = draft
            .rendered
            .expect("movable entry must have rendered path");
        let troot_path = PathBuf::from(&troot.path);
        let source_lower = fold_path_key(&draft.source_path);

        let is_path_taken = |candidate: &Path,
                             occupied_exact: &HashSet<PathBuf>,
                             occupied_lower: &HashSet<String>|
         -> bool {
            let cand_lower = fold_path_key(candidate);
            // 同批次其他条目已占用该目标路径
            if occupied_exact.contains(candidate) || occupied_lower.contains(&cand_lower) {
                return true;
            }
            // 允许当前歌曲自身仅大小写变化的重命名（如 song.flac -> Song.flac）
            if cand_lower == source_lower {
                return false;
            }
            // 目标已在磁盘存在且不是本批将要腾空的源文件
            if candidate.exists() && !movable_source_keys.contains(&cand_lower) {
                return true;
            }
            false
        };

        let mut chosen_stem = rendered.file_stem.clone();
        let mut chosen_path = rendered.to_target_path(&troot_path, None);
        let mut status = OrganizeItemStatus::Move;
        let mut reason = draft.reason;

        if is_path_taken(&chosen_path, &occupied_exact, &occupied_lower) {
            match conflict_policy {
                OrganizeConflictPolicy::Skip => {
                    status = OrganizeItemStatus::SkippedConflict;
                    reason = Some("目标路径已存在重名文件，已按冲突策略跳过".to_string());
                    skipped_conflict_count += 1;
                    // 本曲不移动，因此其源路径仍保持占用，避免后续曲目撞过来
                    occupied_exact.insert(draft.source_path.clone());
                    occupied_lower.insert(source_lower);
                    entries.push(PlannedSongMove {
                        preview: OrganizePreviewItem {
                            song_id: draft.song.id,
                            title: draft.song.title,
                            artist: draft.song.artist,
                            album: draft.song.album,
                            source_path: draft.song.path,
                            target_path: chosen_path.to_string_lossy().into_owned(),
                            source_relative: draft.source_relative,
                            target_relative: rendered.to_relative_string(None),
                            source_root_id: draft.source_root.as_ref().map(|r| r.id),
                            target_root_id: Some(troot.id),
                            status,
                            reason,
                            sidecars: Vec::new(),
                        },
                        source_root_path: draft.source_root.map(|r| PathBuf::from(r.path)),
                        lyrics_source_path: draft.song.lyrics_source_path,
                    });
                    continue;
                }
                OrganizeConflictPolicy::Suffix => {
                    let mut seq = 2usize;
                    loop {
                        let candidate_stem = format!("{} ({seq})", rendered.file_stem);
                        let candidate_path =
                            rendered.to_target_path(&troot_path, Some(&candidate_stem));
                        if !is_path_taken(&candidate_path, &occupied_exact, &occupied_lower) {
                            chosen_stem = candidate_stem;
                            chosen_path = candidate_path;
                            status = OrganizeItemStatus::ConflictRenamed;
                            reason = Some(format!(
                                "目标重名冲突，已自动消歧为序号 ({seq}){}",
                                reason
                                    .as_deref()
                                    .map(|r| format!("；{r}"))
                                    .unwrap_or_default()
                            ));
                            break;
                        }
                        seq += 1;
                    }
                }
            }
        }

        occupied_exact.insert(chosen_path.clone());
        occupied_lower.insert(fold_path_key(&chosen_path));

        // 规划联动 Sidecar 目标路径
        let mut sidecar_plans = Vec::new();
        let target_parent = chosen_path.parent().unwrap_or(&troot_path);
        for (action, sc_src, sc_ext) in &draft.sidecars {
            let sc_dst = target_parent.join(format!("{chosen_stem}.{sc_ext}"));
            if sc_dst == *sc_src {
                continue;
            }
            let sc_dst_lower = fold_path_key(&sc_dst);
            let sc_src_lower = fold_path_key(sc_src);
            let sc_conflict = occupied_exact.contains(&sc_dst)
                || occupied_lower.contains(&sc_dst_lower)
                || (sc_dst_lower != sc_src_lower
                    && sc_dst.exists()
                    && !movable_source_keys.contains(&sc_dst_lower));
            if sc_conflict {
                continue;
            }
            occupied_exact.insert(sc_dst.clone());
            occupied_lower.insert(sc_dst_lower);
            sidecar_plans.push(OrganizeSidecarPlan {
                action: *action,
                source_path: sc_src.to_string_lossy().into_owned(),
                target_path: sc_dst.to_string_lossy().into_owned(),
            });
        }

        // 可选：目录共享封面按需复制到目标目录（原目录封面不动）
        if let Some(dir_cover) = draft.dir_cover_source {
            let same_dir = draft.source_path.parent() == Some(target_parent);
            if !same_dir
                && !planned_dir_cover_dirs.contains(target_parent)
                && !dir_has_shared_cover(target_parent)
                && let Some(file_name) = dir_cover.file_name()
            {
                let dst_cover = target_parent.join(file_name);
                if !dst_cover.exists() {
                    planned_dir_cover_dirs.insert(target_parent.to_path_buf());
                    sidecar_plans.push(OrganizeSidecarPlan {
                        action: OrganizeSidecarAction::CopyDirCover,
                        source_path: dir_cover.to_string_lossy().into_owned(),
                        target_path: dst_cover.to_string_lossy().into_owned(),
                    });
                }
            }
        }

        will_move_count += 1;
        if status == OrganizeItemStatus::ConflictRenamed {
            conflict_renamed_count += 1;
        }
        sidecar_operations_count += sidecar_plans.len();

        entries.push(PlannedSongMove {
            preview: OrganizePreviewItem {
                song_id: draft.song.id,
                title: draft.song.title,
                artist: draft.song.artist,
                album: draft.song.album,
                source_path: draft.song.path,
                target_path: chosen_path.to_string_lossy().into_owned(),
                source_relative: draft.source_relative,
                target_relative: rendered.to_relative_string(Some(&chosen_stem)),
                source_root_id: draft.source_root.as_ref().map(|r| r.id),
                target_root_id: Some(troot.id),
                status,
                reason,
                sidecars: sidecar_plans,
            },
            source_root_path: draft.source_root.map(|r| PathBuf::from(r.path)),
            lyrics_source_path: draft.song.lyrics_source_path,
        });
    }

    let plan_hash = compute_plan_hash(&parsed.normalized, &entries);
    let blocked_by_read_only = read_only_blocked_count > 0 || target_root_ro;

    Ok(ComputedOrganizePlan {
        template: parsed.normalized,
        plan_hash,
        total_songs: entries.len(),
        will_move_count,
        conflict_renamed_count,
        unchanged_count,
        read_only_blocked_count,
        skipped_conflict_count,
        skipped_missing_count,
        skipped_no_root_count,
        sidecar_operations_count,
        blocked_by_read_only,
        entries,
    })
}

/// 为当前计划计算确定性 SHA-256 摘要（覆盖所有待移动条目与只读阻断态）。
fn compute_plan_hash(template: &str, entries: &[PlannedSongMove]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(template.as_bytes());
    hasher.update(b"\n");
    for entry in entries {
        let item = &entry.preview;
        if !matches!(
            item.status,
            OrganizeItemStatus::Move
                | OrganizeItemStatus::ConflictRenamed
                | OrganizeItemStatus::SkippedReadOnly
        ) {
            continue;
        }
        hasher.update(item.song_id.to_string().as_bytes());
        hasher.update(b"|");
        hasher.update(item.source_path.as_bytes());
        hasher.update(b"->");
        hasher.update(item.target_path.as_bytes());
        hasher.update(b"\n");
        for sc in &item.sidecars {
            hasher.update(sc.source_path.as_bytes());
            hasher.update(b"=>");
            hasher.update(sc.target_path.as_bytes());
            hasher.update(b"\n");
        }
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// 预览按模板整理曲库路径的变更 Diff（严格只读，不改动任何磁盘文件与数据库）。
///
/// # 参数
/// - `settings`：全局配置
/// - `request`：预览请求参数
///
/// # 返回值
/// - `MeloResult<OrganizePreviewResponse>`：汇总统计、校验摘要与逐条 Diff 列表
pub async fn preview_library_organize(
    settings: &Settings,
    request: &OrganizePreviewRequest,
) -> MeloResult<OrganizePreviewResponse> {
    let plan = compute_organize_plan(
        settings,
        &request.template,
        &request.rules,
        request.root_id,
        request.song_ids.as_deref(),
        request.target_root_id,
        request.conflict_policy,
        request.copy_dir_cover,
    )
    .await?;

    let limit = request.limit.unwrap_or(DEFAULT_PREVIEW_LIMIT).max(1);
    let truncated = plan.entries.len() > limit;
    let items: Vec<OrganizePreviewItem> = plan
        .entries
        .into_iter()
        .take(limit)
        .map(|e| e.preview)
        .collect();

    Ok(OrganizePreviewResponse {
        template: plan.template,
        plan_hash: plan.plan_hash,
        total_songs: plan.total_songs,
        will_move_count: plan.will_move_count,
        conflict_renamed_count: plan.conflict_renamed_count,
        unchanged_count: plan.unchanged_count,
        read_only_blocked_count: plan.read_only_blocked_count,
        skipped_conflict_count: plan.skipped_conflict_count,
        skipped_missing_count: plan.skipped_missing_count,
        skipped_no_root_count: plan.skipped_no_root_count,
        sidecar_operations_count: plan.sidecar_operations_count,
        blocked_by_read_only: plan.blocked_by_read_only,
        truncated,
        items,
    })
}

/// 计算文件的整文件 SHA-256 哈希（用于跨卷复制后完整性校验）。
fn file_sha256(path: &Path) -> MeloResult<[u8; 32]> {
    let mut file = fs::File::open(path)
        .map_err(|err| MeloError::Message(format!("open_for_hash_failed:{err}")))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|err| MeloError::Message(format!("read_for_hash_failed:{err}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

/// 生成位于目标目录内的安全临时中转路径。
fn build_temp_sibling_path(target: &Path) -> MeloResult<PathBuf> {
    let parent = target
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_target_parent".to_string()))?;
    let nonce = TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let ext = target.extension().and_then(|e| e.to_str()).unwrap_or("tmp");
    Ok(parent.join(format!(".melo-org-{pid}-{nonce}.{ext}")))
}

/// 原子移动单个文件：
/// 1. 自动创建目标父目录；
/// 2. 若仅大小写变化（`a.flac -> A.flac`），先经同目录临时名两步中转，兼容大小写不敏感文件系统；
/// 3. 同卷优先 `fs::rename`；
/// 4. 跨卷降级为「复制到目标同目录临时文件 -> SHA-256 整文件校验 -> 原子 `rename` -> 清理源文件」。
fn move_file_atomic_with_verify(src: &Path, dst: &Path) -> MeloResult<()> {
    if src == dst {
        return Ok(());
    }
    if dst.components().any(|c| c == Component::ParentDir) {
        return Err(MeloError::Message("unsafe_target_path".to_string()));
    }
    let parent = dst
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_target_parent".to_string()))?;
    fs::create_dir_all(parent)
        .map_err(|err| MeloError::Message(format!("create_target_dir_failed:{err}")))?;

    // 仅大小写变更时走两步中转，避免大小写不敏感 FS 下 rename 静默失效或误判已存在
    if fold_path_key(src) == fold_path_key(dst) {
        let staging = build_temp_sibling_path(dst)?;
        fs::rename(src, &staging)
            .map_err(|err| MeloError::Message(format!("case_rename_stage1_failed:{err}")))?;
        if let Err(err) = fs::rename(&staging, dst) {
            let _ = fs::rename(&staging, src);
            return Err(MeloError::Message(format!(
                "case_rename_stage2_failed:{err}"
            )));
        }
        return Ok(());
    }

    if dst.exists() {
        return Err(MeloError::Message(format!(
            "target_already_exists:{}",
            dst.display()
        )));
    }

    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            let src_hash = file_sha256(src)?;
            let staging = build_temp_sibling_path(dst)?;
            if let Err(err) = fs::copy(src, &staging) {
                let _ = fs::remove_file(&staging);
                return Err(MeloError::Message(format!(
                    "cross_volume_copy_failed:{err}"
                )));
            }
            let copied_hash = match file_sha256(&staging) {
                Ok(h) => h,
                Err(err) => {
                    let _ = fs::remove_file(&staging);
                    return Err(err);
                }
            };
            if copied_hash != src_hash {
                let _ = fs::remove_file(&staging);
                return Err(MeloError::Message(
                    "cross_volume_hash_mismatch: aborted source removal".to_string(),
                ));
            }
            if let Err(err) = fs::rename(&staging, dst) {
                let _ = fs::remove_file(&staging);
                return Err(MeloError::Message(format!(
                    "cross_volume_commit_failed:{err}"
                )));
            }
            if let Err(err) = fs::remove_file(src) {
                // 极少见：源文件移除失败时撤回目标，防止双份残留
                let _ = fs::remove_file(dst);
                return Err(MeloError::Message(format!(
                    "cross_volume_remove_source_failed:{err}"
                )));
            }
            Ok(())
        }
    }
}

/// 原子复制单个文件（用于目录共享封面按需复制），不改动源文件。
fn copy_file_atomic(src: &Path, dst: &Path) -> MeloResult<()> {
    let parent = dst
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_target_parent".to_string()))?;
    fs::create_dir_all(parent)
        .map_err(|err| MeloError::Message(format!("create_target_dir_failed:{err}")))?;
    if dst.exists() {
        return Ok(());
    }
    let staging = build_temp_sibling_path(dst)?;
    if let Err(err) = fs::copy(src, &staging) {
        let _ = fs::remove_file(&staging);
        return Err(MeloError::Message(format!("copy_dir_cover_failed:{err}")));
    }
    if let Err(err) = fs::rename(&staging, dst) {
        let _ = fs::remove_file(&staging);
        return Err(MeloError::Message(format!("commit_dir_cover_failed:{err}")));
    }
    Ok(())
}

/// 将单首曲目中已移出或复制的磁盘文件逆序回滚回原位。
fn rollback_track_fs_ops(moved_pairs: &[(PathBuf, PathBuf)], copied_files: &[PathBuf]) {
    for copied in copied_files.iter().rev() {
        let _ = fs::remove_file(copied);
    }
    for (src, dst) in moved_pairs.iter().rev() {
        let _ = move_file_atomic_with_verify(dst, src);
    }
}

/// 清理源曲库根目录内部彻底变空的目录（从深到浅递归向上，绝不删除曲库根目录本身）。
fn prune_empty_source_dirs(dirs_with_roots: &[(PathBuf, PathBuf)]) -> usize {
    // 按路径深度倒序去重，先删最深叶子目录
    let mut by_depth: BTreeMap<usize, Vec<(PathBuf, PathBuf)>> = BTreeMap::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for (dir, root) in dirs_with_roots {
        if seen.insert(dir.clone()) {
            let depth = dir.components().count();
            by_depth
                .entry(depth)
                .or_default()
                .push((dir.clone(), root.clone()));
        }
    }

    let mut pruned = 0usize;
    for (_, list) in by_depth.into_iter().rev() {
        for (start_dir, root) in list {
            let mut cursor = start_dir;
            while cursor != root && cursor.starts_with(&root) {
                match fs::remove_dir(&cursor) {
                    Ok(()) => {
                        pruned += 1;
                        match cursor.parent() {
                            Some(p) => cursor = p.to_path_buf(),
                            None => break,
                        }
                    }
                    Err(_) => break,
                }
            }
        }
    }
    pruned
}

/// 执行按模板路径整理（成组原子移动音频与同名 Sidecar，并事务同步 SQLite 保持不断链）。
///
/// 安全保证：
/// - 任一曲目或目标根目录处于只读保护时直接拒绝并返回 `MeloError::LibraryReadOnly`（HTTP 403）；
/// - 传入 `expected_plan_hash` 时与当前重算计划核对，不一致时返回 `organize_plan_stale`（HTTP 409）；
/// - 同一批次内自动处理链式移动顺序（如 `A -> B`、`B -> C`）；
/// - 单首曲目任一 Sidecar 或 SQLite 更新失败时，自动将该首已移出的磁盘文件逆序回滚回原位。
///
/// # 参数
/// - `settings`：全局配置
/// - `request`：执行请求参数
///
/// # 返回值
/// - `MeloResult<OrganizeApplyResponse>`：执行统计与失败明细
pub async fn apply_library_organize(
    settings: &Settings,
    request: &OrganizeApplyRequest,
) -> MeloResult<OrganizeApplyResponse> {
    let plan = compute_organize_plan(
        settings,
        &request.template,
        &request.rules,
        request.root_id,
        request.song_ids.as_deref(),
        request.target_root_id,
        request.conflict_policy,
        request.copy_dir_cover,
    )
    .await?;

    if plan.blocked_by_read_only {
        return Err(MeloError::LibraryReadOnly);
    }

    if let Some(expected) = request
        .expected_plan_hash
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && expected != plan.plan_hash
    {
        return Err(MeloError::Message("organize_plan_stale".to_string()));
    }

    let unchanged_songs = plan.unchanged_count;
    let skipped_songs =
        plan.skipped_conflict_count + plan.skipped_missing_count + plan.skipped_no_root_count;

    // 抽出所有待移动条目，按依赖顺序排好（目标路径撞上另一首源路径时，先移后一首；真环则通过临时名解环）
    let mut movables: Vec<PlannedSongMove> = plan
        .entries
        .into_iter()
        .filter(|e| {
            matches!(
                e.preview.status,
                OrganizeItemStatus::Move | OrganizeItemStatus::ConflictRenamed
            )
        })
        .collect();

    if movables.is_empty() {
        return Ok(OrganizeApplyResponse {
            plan_hash: plan.plan_hash,
            moved_songs: 0,
            moved_sidecars: 0,
            unchanged_songs,
            skipped_songs,
            failed_songs: 0,
            pruned_empty_dirs: 0,
            errors: Vec::new(),
        });
    }

    // 简单拓扑排序：优先执行「目标路径不在剩余源路径集合中」的曲目
    let mut ordered = Vec::with_capacity(movables.len());
    let mut staged_ring_moves: HashMap<i64, PathBuf> = HashMap::new();
    while !movables.is_empty() {
        let remaining_sources: HashSet<String> = movables
            .iter()
            .map(|m| fold_path_key(Path::new(&m.preview.source_path)))
            .collect();

        let ready_idx = movables.iter().position(|m| {
            let src_k = fold_path_key(Path::new(&m.preview.source_path));
            let dst_k = fold_path_key(Path::new(&m.preview.target_path));
            dst_k == src_k || !remaining_sources.contains(&dst_k)
        });

        if let Some(idx) = ready_idx {
            ordered.push(movables.remove(idx));
        } else {
            // 遇到交换环（例如 A -> B 且 B -> A）：先将首条音频中转至同目录临时文件打破循环
            let entry = movables.remove(0);
            let src = PathBuf::from(&entry.preview.source_path);
            let tmp = build_temp_sibling_path(&src)?;
            move_file_atomic_with_verify(&src, &tmp)?;
            staged_ring_moves.insert(entry.preview.song_id, tmp);
            ordered.push(entry);
        }
    }

    let pool = connect(settings).await?;
    let mut moved_songs = 0usize;
    let mut moved_sidecars = 0usize;
    let mut errors: Vec<OrganizeApplyErrorItem> = Vec::new();
    let mut prune_candidates: Vec<(PathBuf, PathBuf)> = Vec::new();

    for entry in ordered {
        let song_id = entry.preview.song_id;
        let orig_source = PathBuf::from(&entry.preview.source_path);
        let actual_source = staged_ring_moves
            .remove(&song_id)
            .unwrap_or_else(|| orig_source.clone());
        let target_path = PathBuf::from(&entry.preview.target_path);

        let mut moved_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut copied_files: Vec<PathBuf> = Vec::new();
        let mut sidecar_path_map: HashMap<String, String> = HashMap::new();

        // 1. 移动音频本体
        if let Err(err) = move_file_atomic_with_verify(&actual_source, &target_path) {
            // 若此前被环解 staging 过，尝试恢复到 orig_source
            if actual_source != orig_source {
                let _ = move_file_atomic_with_verify(&actual_source, &orig_source);
            }
            errors.push(OrganizeApplyErrorItem {
                song_id,
                source_path: entry.preview.source_path,
                target_path: entry.preview.target_path,
                error: err.to_string(),
            });
            continue;
        }
        moved_pairs.push((orig_source.clone(), target_path.clone()));

        // 2. 成组移动同名 Sidecar 或按需复制目录封面
        let mut sidecar_err: Option<String> = None;
        for sc in &entry.preview.sidecars {
            let sc_src = PathBuf::from(&sc.source_path);
            let sc_dst = PathBuf::from(&sc.target_path);
            match sc.action {
                OrganizeSidecarAction::MoveLyrics | OrganizeSidecarAction::MoveCover => {
                    if let Err(err) = move_file_atomic_with_verify(&sc_src, &sc_dst) {
                        sidecar_err = Some(err.to_string());
                        break;
                    }
                    moved_pairs.push((sc_src, sc_dst));
                    sidecar_path_map.insert(sc.source_path.clone(), sc.target_path.clone());
                }
                OrganizeSidecarAction::CopyDirCover => {
                    if let Err(err) = copy_file_atomic(&sc_src, &sc_dst) {
                        sidecar_err = Some(err.to_string());
                        break;
                    }
                    copied_files.push(sc_dst);
                }
            }
        }

        if let Some(err_msg) = sidecar_err {
            rollback_track_fs_ops(&moved_pairs, &copied_files);
            errors.push(OrganizeApplyErrorItem {
                song_id,
                source_path: entry.preview.source_path,
                target_path: entry.preview.target_path,
                error: err_msg,
            });
            continue;
        }

        // 3. 在事务内同步更新 SQLite（保持 songs.id、audio_hash、评分、歌单、统计完全不断链）
        let now = crate::core::db::now_text();
        let new_lyrics_path = entry
            .lyrics_source_path
            .as_ref()
            .and_then(|old| sidecar_path_map.get(old).cloned())
            .or_else(|| entry.lyrics_source_path.clone());
        let file_stats = LibraryRepository::file_stats(&target_path).ok();

        let db_res: Result<(), MeloError> = async {
            let mut tx = pool
                .begin()
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;

            if let Some(stats) = file_stats {
                sqlx::query(
                    "UPDATE songs
                     SET path = ?,
                         relative_path = ?,
                         root_id = ?,
                         lyrics_source_path = ?,
                         file_size = ?,
                         file_mtime = ?,
                         scan_fingerprint = ?,
                         updated_at = ?
                     WHERE id = ?",
                )
                .bind(&entry.preview.target_path)
                .bind(&entry.preview.target_relative)
                .bind(entry.preview.target_root_id)
                .bind(&new_lyrics_path)
                .bind(stats.size)
                .bind(stats.mtime)
                .bind(stats.fingerprint)
                .bind(&now)
                .bind(song_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            } else {
                sqlx::query(
                    "UPDATE songs
                     SET path = ?,
                         relative_path = ?,
                         root_id = ?,
                         lyrics_source_path = ?,
                         updated_at = ?
                     WHERE id = ?",
                )
                .bind(&entry.preview.target_path)
                .bind(&entry.preview.target_relative)
                .bind(entry.preview.target_root_id)
                .bind(&new_lyrics_path)
                .bind(&now)
                .bind(song_id)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }

            // 同步更新单曲外置封面的 artwork_refs.source_path
            for (old_sc, new_sc) in &sidecar_path_map {
                sqlx::query(
                    "UPDATE artwork_refs SET source_path = ?, updated_at = ? WHERE source_path = ?",
                )
                .bind(new_sc)
                .bind(&now)
                .bind(old_sc)
                .execute(&mut *tx)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            }

            tx.commit()
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            Ok(())
        }
        .await;

        if let Err(err) = db_res {
            rollback_track_fs_ops(&moved_pairs, &copied_files);
            errors.push(OrganizeApplyErrorItem {
                song_id,
                source_path: entry.preview.source_path,
                target_path: entry.preview.target_path,
                error: err.to_string(),
            });
            continue;
        }

        moved_songs += 1;
        moved_sidecars += entry.preview.sidecars.len();

        if request.prune_empty_dirs
            && let (Some(src_parent), Some(src_root)) =
                (orig_source.parent(), entry.source_root_path.as_ref())
        {
            prune_candidates.push((src_parent.to_path_buf(), src_root.clone()));
        }
    }

    let pruned_empty_dirs = if request.prune_empty_dirs && !prune_candidates.is_empty() {
        prune_empty_source_dirs(&prune_candidates)
    } else {
        0
    };

    Ok(OrganizeApplyResponse {
        plan_hash: plan.plan_hash,
        moved_songs,
        moved_sidecars,
        unchanged_songs,
        skipped_songs,
        failed_songs: errors.len(),
        pruned_empty_dirs,
        errors,
    })
}
