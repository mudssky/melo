//! 曲库路径整理功能的请求/响应 DTO、冲突策略与预览状态定义。

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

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
