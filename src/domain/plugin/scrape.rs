//! 宿主机预制的一站式多源元数据、高清封面与逐字歌词聚合刮削编排器。
//!
//! 设计要点：
//! - 并发聚合多源 `metadata` 插件并按标题/艺人/专辑/时长计算归一化匹配置信度，单源失败不阻断其它源
//! - 两阶段精准解析：先按 `(plugin_id, external_id)` 拉取同源逐字歌词，未命中或无歌词能力时按优先级回落至其它已启用 `lyrics` 插件
//! - 封面预览与落盘一律经插件受控 `http_bridge` 代理抓取，规避前端 CORS/防盗链并强制校验 `permissions.domains`
//! - 写回完全复用 `LibraryService::update_song_tags_with_policy`、`modify_library_songs` 与 `save_song_assets`，严格遵守只读保护与 Overlay 策略

use std::collections::BTreeMap;

use base64::Engine as _;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use utoipa::ToSchema;

use super::contracts::{
    LyricsSearchRequest, MetadataScrapeRequest, PluginLyricsCandidate, PluginMetadataCandidate,
};
use super::error::{PluginError, PluginResult};
use super::manifest::PluginCapability;
use super::registry::PluginRegistry;
use crate::core::config::settings::{MetadataSaveStrategy, Settings};
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::library::service::LibraryService;
use crate::domain::library::sidecar::{
    AssetSaveTarget, SaveCoverScope, SaveSongAssetsInput, save_song_assets,
};
use crate::domain::library::tag_writer::EmbeddedTagPatch;
use crate::domain::library::tags::{ModifySongsRequest, modify_library_songs};

/// 聚合搜索单插件失败记录（避免单个源故障拖垮全量聚合）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScrapePluginError {
    /// 失败的插件 ID。
    pub plugin_id: String,
    /// 可读错误说明。
    pub message: String,
}

/// 聚合元数据搜索请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeSearchRequest {
    /// 曲目标题（必填）。
    pub title: String,
    /// 可选艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选曲目时长（秒，用于时长吻合度打分）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 可选文件名提示（不含完整磁盘路径）。
    #[serde(default)]
    pub file_name_hint: Option<String>,
    /// 可选限定查询的插件 ID 列表；留空时查询全部已启用 `metadata` 插件。
    #[serde(default)]
    pub plugin_ids: Option<Vec<String>>,
}

/// 聚合元数据候选条目（附带来源名称与宿主归一化匹配分）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScrapeMetadataItem {
    /// 来源插件 ID。
    pub plugin_id: String,
    /// 来源插件展示名称。
    pub plugin_name: String,
    /// 宿主机计算的综合匹配置信度（`0.0..=1.0`）。
    pub match_score: f32,
    /// 候选元数据主体。
    #[serde(flatten)]
    pub candidate: PluginMetadataCandidate,
}

/// 聚合元数据搜索响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeSearchResponse {
    /// 按 `(match_score DESC, priority ASC)` 排序后的聚合候选列表。
    pub candidates: Vec<ScrapeMetadataItem>,
    /// 单个插件超时或报错的明细列表。
    pub errors: Vec<ScrapePluginError>,
}

/// 两阶段解析请求（根据选中的元数据候选拉取精准歌词与跨域安全封面预览）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeResolveRequest {
    /// 选中元数据候选的来源插件 ID。
    pub plugin_id: String,
    /// 候选携带的平台曲目 ID（用于同源两阶段精准查词）。
    #[serde(default)]
    pub external_id: Option<String>,
    /// 曲目标题。
    pub title: String,
    /// 可选艺人名。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选时长（秒）。
    #[serde(default)]
    pub duration_seconds: Option<f64>,
    /// 候选封面 URL（若 `fetch_cover != false` 则由宿主经白名单代理抓取并探测分辨率）。
    #[serde(default)]
    pub cover_url: Option<String>,
    /// 是否经宿主代理抓取封面预览与分辨率（默认 `true`）。
    #[serde(default)]
    pub fetch_cover: Option<bool>,
    /// 可选显式指定歌词源插件 ID（用于工作台「换歌词源」功能）。
    #[serde(default)]
    pub lyrics_plugin_id: Option<String>,
    /// 是否优先请求逐字歌词（默认 `true`）。
    #[serde(default)]
    pub prefer_verbatim: Option<bool>,
}

/// 两阶段解析响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeResolveResponse {
    /// 命中的歌词候选列表（含逐字/同步/译文）。
    pub lyrics_candidates: Vec<PluginLyricsCandidate>,
    /// 实际命中的歌词来源插件 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_lyrics_plugin_id: Option<String>,
    /// 跨域安全的封面预览 Data URL（`data:image/...;base64,...`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_preview_data_url: Option<String>,
    /// 封面 MIME 类型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_mime: Option<String>,
    /// 封面像素宽度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_width: Option<u32>,
    /// 封面像素高度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_height: Option<u32>,
    /// 歌词源或封面抓取过程中的局部错误明细。
    pub errors: Vec<ScrapePluginError>,
}

/// 刮削结果应用模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScrapeApplyMode {
    /// 仅补全当前为空的字段/缺失封面/缺失歌词（批量补全默认安全模式）。
    #[default]
    OnlyEmpty,
    /// 覆盖所有勾选提交的字段与资产。
    Overwrite,
}

/// 待应用的元数据字段补丁（仅勾选的字段填 `Some(...)`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeApplyFields {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub album_artist: Option<String>,
    #[serde(default)]
    pub year: Option<i32>,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub track_number: Option<u32>,
    #[serde(default)]
    pub disc_number: Option<u32>,
    #[serde(default)]
    pub bpm: Option<u32>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub grouping: Option<String>,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default)]
    pub composer: Option<String>,
    #[serde(default)]
    pub lyricist: Option<String>,
    #[serde(default)]
    pub arranger: Option<String>,
}

/// 将刮削结果应用到指定曲目的请求体。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeApplyRequest {
    /// 目标歌曲 ID。
    pub song_id: i64,
    /// 应用模式（默认 `only_empty`）。
    #[serde(default)]
    pub mode: ScrapeApplyMode,
    /// 待写入的元数据字段补丁。
    #[serde(default)]
    pub fields: ScrapeApplyFields,
    /// 是否应用封面。
    #[serde(default)]
    pub apply_cover: bool,
    /// 封面来源插件 ID（使用 `cover_url` 现抓时必填，用于域名白名单校验）。
    #[serde(default)]
    pub cover_plugin_id: Option<String>,
    /// 封面图片 URL。
    #[serde(default)]
    pub cover_url: Option<String>,
    /// 已在解析阶段拉取好的封面 Data URL（优先复用，免二次请求）。
    #[serde(default)]
    pub cover_data_url: Option<String>,
    /// 封面 MIME 类型（可选）。
    #[serde(default)]
    pub cover_mime: Option<String>,
    /// 是否应用歌词。
    #[serde(default)]
    pub apply_lyrics: bool,
    /// 待保存的歌词正文（支持 LRC / YRC / QRC / KRC / 纯文本）。
    #[serde(default)]
    pub lyrics_text: Option<String>,
    /// 歌词格式（`lrc` / `yrc` / `qrc` / `krc` / `txt`）。
    #[serde(default)]
    pub lyrics_format: Option<String>,
    /// 可选元数据保存策略覆盖；留空沿用持久化曲库策略。
    #[serde(default)]
    pub metadata_strategy: Option<MetadataSaveStrategy>,
    /// 可选封面保存目标覆盖；留空沿用持久化曲库策略。
    #[serde(default)]
    pub cover_target: Option<AssetSaveTarget>,
    /// 可选歌词保存目标覆盖；留空沿用持久化曲库策略。
    #[serde(default)]
    pub lyrics_target: Option<AssetSaveTarget>,
    /// 曲库只读时是否允许自动回落本地覆盖层（默认 `true`）。
    #[serde(default)]
    pub allow_overlay_fallback: Option<bool>,
}

/// 刮削结果应用响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeApplyResponse {
    /// 目标歌曲 ID。
    pub song_id: i64,
    /// 实际更新的字段列表。
    pub applied_fields: Vec<String>,
    /// 因 `only_empty` 已有值而被跳过的字段列表。
    pub skipped_fields: Vec<String>,
    /// 本次是否成功保存了封面。
    pub cover_saved: bool,
    /// 本次是否成功保存了歌词。
    pub lyrics_saved: bool,
    /// 元数据实际落盘模式（`embedded` / `overlay`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_mode: Option<String>,
    /// 是否因曲库只读自动回落到了本地覆盖层。
    pub used_overlay_fallback: bool,
}

/// 批量缺失元数据/封面/歌词曲目筛选请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeBatchCandidatesRequest {
    /// 筛选缺少封面的曲目。
    #[serde(default)]
    pub missing_cover: bool,
    /// 筛选缺少歌词的曲目。
    #[serde(default)]
    pub missing_lyrics: bool,
    /// 筛选缺少基础标签（艺人/专辑/年份/流派任一项）的曲目。
    #[serde(default)]
    pub missing_tags: bool,
    /// 可选关键字过滤（匹配标题/艺人/专辑）。
    #[serde(default)]
    pub query: Option<String>,
    /// 返回条数上限（默认 50，最大 200）。
    #[serde(default)]
    pub limit: Option<u32>,
}

/// 批量补全候选取目摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScrapeBatchSongSummary {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 当前标题。
    pub title: String,
    /// 当前艺人。
    pub artist: Option<String>,
    /// 当前专辑。
    pub album: Option<String>,
    /// 当前年份。
    pub year: Option<i32>,
    /// 当前流派。
    pub genre: Option<String>,
    /// 当前时长（秒）。
    pub duration_seconds: Option<f64>,
    /// 是否缺失封面。
    pub missing_cover: bool,
    /// 是否缺失歌词。
    pub missing_lyrics: bool,
    /// 缺失的基础字段名列表（如 `["album", "year"]`）。
    pub missing_tag_fields: Vec<String>,
}

/// 批量缺失曲目筛选响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeBatchCandidatesResponse {
    /// 满足筛选条件的总曲目数。
    pub total_matching: u64,
    /// 当前页返回的候选取目列表。
    pub items: Vec<ScrapeBatchSongSummary>,
}

/// 批量自动匹配与预览请求。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeBatchPreviewRequest {
    /// 待匹配预览的歌曲 ID 列表（单批最多 50 首）。
    pub song_ids: Vec<i64>,
    /// 可选限定元数据插件 ID 列表。
    #[serde(default)]
    pub plugin_ids: Option<Vec<String>>,
    /// 是否同步解析歌词预览（默认 `true`）。
    #[serde(default)]
    pub fetch_lyrics: Option<bool>,
    /// 是否同步抓取封面预览与分辨率（默认 `true`）。
    #[serde(default)]
    pub fetch_cover: Option<bool>,
}

/// 单首歌曲的批量匹配预览 Diff 项。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScrapeBatchPreviewItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 歌曲当前标题。
    pub title: String,
    /// 歌曲当前艺人。
    pub artist: Option<String>,
    /// 歌曲当前专辑。
    pub album: Option<String>,
    /// 自动选中的最高匹配度元数据候选。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_candidate: Option<ScrapeMetadataItem>,
    /// 自动选中的首选歌词候选。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_lyrics: Option<PluginLyricsCandidate>,
    /// 封面预览 Data URL（若拉取成功）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_preview_data_url: Option<String>,
    /// 封面像素宽度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_width: Option<u32>,
    /// 封面像素高度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_height: Option<u32>,
    /// 在 `only_empty` 模式下将会补全的字段名列表（含 `cover` / `lyrics`）。
    pub would_fill_fields: Vec<String>,
    /// 若该曲目未匹配到候选或发生错误时的说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 批量匹配预览响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct ScrapeBatchPreviewResponse {
    /// 逐曲预览 Diff 结果。
    pub items: Vec<ScrapeBatchPreviewItem>,
}

/// 并发聚合所有（或指定）已启用 `metadata` 插件，返回归一化排序的候选列表与单源错误明细。
///
/// # 参数
/// - `registry`：插件注册表
/// - `req`：聚合搜索请求
///
/// # 返回值
/// - `PluginResult<ScrapeSearchResponse>`：聚合候选与错误报告
pub async fn scrape_search(
    registry: &PluginRegistry,
    req: &ScrapeSearchRequest,
) -> PluginResult<ScrapeSearchResponse> {
    let all_targets = match registry
        .resolve_enabled_targets_ordered(None, PluginCapability::Metadata)
        .await
    {
        Ok(list) => list,
        Err(PluginError::MissingCapability(_)) => {
            return Ok(ScrapeSearchResponse::default());
        }
        Err(err) => return Err(err),
    };

    let targets: Vec<_> = match &req.plugin_ids {
        Some(filter) if !filter.is_empty() => all_targets
            .into_iter()
            .filter(|p| filter.iter().any(|id| id == &p.manifest.id))
            .collect(),
        _ => all_targets,
    };

    if targets.is_empty() {
        return Ok(ScrapeSearchResponse::default());
    }

    let plugin_req = MetadataScrapeRequest {
        title: req.title.clone(),
        artist: req.artist.clone(),
        album: req.album.clone(),
        file_name_hint: req.file_name_hint.clone(),
    };
    let budget = registry.budget();

    let indexed_targets: Vec<(usize, _)> = targets.into_iter().enumerate().collect();
    let results: Vec<_> = stream::iter(indexed_targets)
        .map(|(order_idx, plugin)| {
            let plugin_req = plugin_req.clone();
            async move {
                let ctx = registry.invocation_context_for(&plugin).await;
                let res = plugin
                    .invoke_with_context::<_, super::contracts::MetadataScrapeResponse>(
                        "scrapeMetadata",
                        &plugin_req,
                        budget,
                        ctx,
                    )
                    .await;
                (order_idx, plugin, res)
            }
        })
        .buffer_unordered(4)
        .collect()
        .await;

    let mut scored_items: Vec<(usize, ScrapeMetadataItem)> = Vec::new();
    let mut errors = Vec::new();

    for (order_idx, plugin, res) in results {
        let plugin_id = plugin.manifest.id.clone();
        let plugin_name = plugin.manifest.name.clone();
        match res {
            Ok(resp) => {
                for mut candidate in resp.candidates {
                    candidate.plugin_id = Some(plugin_id.clone());
                    let match_score = compute_match_score(req, &candidate);
                    scored_items.push((
                        order_idx,
                        ScrapeMetadataItem {
                            plugin_id: plugin_id.clone(),
                            plugin_name: plugin_name.clone(),
                            match_score,
                            candidate,
                        },
                    ));
                }
            }
            Err(err) => {
                errors.push(ScrapePluginError {
                    plugin_id,
                    message: err.to_string(),
                });
            }
        }
    }

    scored_items.sort_by(|(ord_a, item_a), (ord_b, item_b)| {
        item_b
            .match_score
            .total_cmp(&item_a.match_score)
            .then_with(|| ord_a.cmp(ord_b))
    });

    Ok(ScrapeSearchResponse {
        candidates: scored_items.into_iter().map(|(_, item)| item).collect(),
        errors,
    })
}

/// 两阶段解析选中候选：先按同源 `external_id` 拉取精准逐字歌词（必要时跨源回落），并可选经白名单代理抓取封面预览与分辨率。
///
/// # 参数
/// - `registry`：插件注册表
/// - `req`：两阶段解析请求
///
/// # 返回值
/// - `PluginResult<ScrapeResolveResponse>`：歌词候选与跨域安全封面预览
pub async fn scrape_resolve(
    registry: &PluginRegistry,
    req: &ScrapeResolveRequest,
) -> PluginResult<ScrapeResolveResponse> {
    let mut errors = Vec::new();
    let prefer_verbatim = Some(req.prefer_verbatim.unwrap_or(true));
    let budget = registry.budget();

    // 1. 封面代理抓取与尺寸探测（经由来源插件的白名单 HTTP 桥接）
    let mut cover_preview_data_url = None;
    let mut cover_mime = None;
    let mut cover_width = None;
    let mut cover_height = None;

    if req.fetch_cover.unwrap_or(true)
        && let Some(cover_url) = req
            .cover_url
            .as_deref()
            .map(str::trim)
            .filter(|u| !u.is_empty())
    {
        match registry.http_bridge_for(&req.plugin_id) {
            Ok(bridge) => match bridge.fetch_image_bytes(cover_url, 10 * 1024 * 1024).await {
                Ok(img) => {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&img.bytes);
                    cover_preview_data_url = Some(format!("data:{};base64,{b64}", img.mime));
                    cover_mime = Some(img.mime);
                    cover_width = img.width;
                    cover_height = img.height;
                }
                Err(err) => {
                    errors.push(ScrapePluginError {
                        plugin_id: req.plugin_id.clone(),
                        message: format!("cover_fetch_failed: {err}"),
                    });
                }
            },
            Err(err) => {
                errors.push(ScrapePluginError {
                    plugin_id: req.plugin_id.clone(),
                    message: format!("cover_bridge_unavailable: {err}"),
                });
            }
        }
    }

    // 2. 两阶段歌词解析：优先指定源 / 同源 external_id，未命中再按优先级回落其它已启用 lyrics 源
    let mut lyrics_candidates = Vec::new();
    let mut selected_lyrics_plugin_id = None;

    if let Some(explicit_lyrics_id) = req
        .lyrics_plugin_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let external_id = if explicit_lyrics_id == req.plugin_id {
            req.external_id.clone()
        } else {
            None
        };
        let lyrics_req = LyricsSearchRequest {
            title: req.title.clone(),
            artist: req.artist.clone(),
            album: req.album.clone(),
            duration_seconds: req.duration_seconds,
            external_id,
            prefer_verbatim,
        };
        match registry
            .resolve_enabled_targets_ordered(Some(explicit_lyrics_id), PluginCapability::Lyrics)
            .await
        {
            Ok(targets) => {
                let plugin = &targets[0];
                let ctx = registry.invocation_context_for(plugin).await;
                match plugin
                    .invoke_with_context::<_, super::contracts::LyricsSearchResponse>(
                        "searchLyrics",
                        &lyrics_req,
                        budget,
                        ctx,
                    )
                    .await
                {
                    Ok(resp) => {
                        for mut c in resp.candidates {
                            c.plugin_id = Some(explicit_lyrics_id.to_string());
                            lyrics_candidates.push(c);
                        }
                        if !lyrics_candidates.is_empty() {
                            selected_lyrics_plugin_id = Some(explicit_lyrics_id.to_string());
                        }
                    }
                    Err(err) => errors.push(ScrapePluginError {
                        plugin_id: explicit_lyrics_id.to_string(),
                        message: err.to_string(),
                    }),
                }
            }
            Err(err) => errors.push(ScrapePluginError {
                plugin_id: explicit_lyrics_id.to_string(),
                message: err.to_string(),
            }),
        }
    } else if let Ok(all_lyrics_plugins) = registry
        .resolve_enabled_targets_ordered(None, PluginCapability::Lyrics)
        .await
    {
        // 把与元数据候选同源的插件排在最前面优先尝试两阶段精准查词
        let mut ordered = Vec::with_capacity(all_lyrics_plugins.len());
        if let Some(pos) = all_lyrics_plugins
            .iter()
            .position(|p| p.manifest.id == req.plugin_id)
        {
            ordered.push(all_lyrics_plugins[pos].clone());
            for (i, p) in all_lyrics_plugins.into_iter().enumerate() {
                if i != pos {
                    ordered.push(p);
                }
            }
        } else {
            ordered = all_lyrics_plugins;
        }

        for plugin in ordered {
            let pid = plugin.manifest.id.clone();
            let is_same_source = pid == req.plugin_id;
            let lyrics_req = LyricsSearchRequest {
                title: req.title.clone(),
                artist: req.artist.clone(),
                album: req.album.clone(),
                duration_seconds: req.duration_seconds,
                external_id: if is_same_source {
                    req.external_id.clone()
                } else {
                    None
                },
                prefer_verbatim,
            };
            let ctx = registry.invocation_context_for(&plugin).await;
            match plugin
                .invoke_with_context::<_, super::contracts::LyricsSearchResponse>(
                    "searchLyrics",
                    &lyrics_req,
                    budget,
                    ctx,
                )
                .await
            {
                Ok(resp) if !resp.candidates.is_empty() => {
                    for mut c in resp.candidates {
                        c.plugin_id = Some(pid.clone());
                        lyrics_candidates.push(c);
                    }
                    selected_lyrics_plugin_id = Some(pid);
                    break;
                }
                Ok(_) => {}
                Err(err) => {
                    errors.push(ScrapePluginError {
                        plugin_id: pid,
                        message: err.to_string(),
                    });
                }
            }
        }
    }

    Ok(ScrapeResolveResponse {
        lyrics_candidates,
        selected_lyrics_plugin_id,
        cover_preview_data_url,
        cover_mime,
        cover_width,
        cover_height,
        errors,
    })
}

/// 将选定的刮削字段、高清封面与歌词按 `only_empty` / `overwrite` 模式安全写入目标曲目。
///
/// # 参数
/// - `library`：媒体库服务
/// - `registry`：插件注册表（用于按白名单代理拉取封面）
/// - `req`：应用请求体
///
/// # 返回值
/// - `MeloResult<ScrapeApplyResponse>`：写入与跳过字段汇总
pub async fn scrape_apply(
    library: &LibraryService,
    registry: &PluginRegistry,
    req: &ScrapeApplyRequest,
) -> MeloResult<ScrapeApplyResponse> {
    let existing = load_existing_song_fields(library.settings(), req.song_id).await?;
    let overwrite = req.mode == ScrapeApplyMode::Overwrite;

    let mut applied_fields = Vec::new();
    let mut skipped_fields = Vec::new();

    let mut patch = EmbeddedTagPatch::default();
    let mut extended_set_fields = BTreeMap::new();

    apply_opt_str_field(
        "title",
        req.fields.title.as_deref(),
        Some(existing.title.as_str()),
        overwrite,
        &mut patch.title,
        &mut applied_fields,
        &mut skipped_fields,
    );
    apply_opt_str_field(
        "artist",
        req.fields.artist.as_deref(),
        existing.artist.as_deref(),
        overwrite,
        &mut patch.artist,
        &mut applied_fields,
        &mut skipped_fields,
    );
    apply_opt_str_field(
        "album",
        req.fields.album.as_deref(),
        existing.album.as_deref(),
        overwrite,
        &mut patch.album,
        &mut applied_fields,
        &mut skipped_fields,
    );
    apply_opt_str_field(
        "album_artist",
        req.fields.album_artist.as_deref(),
        existing.album_artist.as_deref(),
        overwrite,
        &mut patch.album_artist,
        &mut applied_fields,
        &mut skipped_fields,
    );
    apply_opt_str_field(
        "genre",
        req.fields.genre.as_deref(),
        existing.genre.as_deref(),
        overwrite,
        &mut patch.genre,
        &mut applied_fields,
        &mut skipped_fields,
    );

    if let Some(track_no) = req.fields.track_number.filter(|v| *v > 0) {
        if overwrite || existing.track_no.is_none_or(|v| v <= 0) {
            patch.track_no = Some(track_no);
            applied_fields.push("track_number".to_string());
        } else {
            skipped_fields.push("track_number".to_string());
        }
    }
    if let Some(disc_no) = req.fields.disc_number.filter(|v| *v > 0) {
        if overwrite || existing.disc_no.is_none_or(|v| v <= 0) {
            patch.disc_no = Some(disc_no);
            applied_fields.push("disc_number".to_string());
        } else {
            skipped_fields.push("disc_number".to_string());
        }
    }
    if let Some(year) = req.fields.year.filter(|v| *v > 0) {
        if overwrite || existing.year.is_none_or(|v| v <= 0) {
            patch.year = Some(year);
            extended_set_fields.insert("year".to_string(), year.to_string());
            applied_fields.push("year".to_string());
        } else {
            skipped_fields.push("year".to_string());
        }
    }
    if let Some(bpm) = req.fields.bpm.filter(|v| *v > 0) {
        if overwrite || existing.bpm.is_none_or(|v| v <= 0) {
            patch.bpm = Some(bpm);
            extended_set_fields.insert("bpm".to_string(), bpm.to_string());
            applied_fields.push("bpm".to_string());
        } else {
            skipped_fields.push("bpm".to_string());
        }
    }

    let ext_pairs: [(&str, Option<&str>, Option<&str>); 6] = [
        (
            "language",
            req.fields.language.as_deref(),
            existing.language.as_deref(),
        ),
        (
            "grouping",
            req.fields.grouping.as_deref(),
            existing.grouping.as_deref(),
        ),
        (
            "comment",
            req.fields.comment.as_deref(),
            existing.comment.as_deref(),
        ),
        (
            "composer",
            req.fields.composer.as_deref(),
            existing.composer.as_deref(),
        ),
        (
            "lyricist",
            req.fields.lyricist.as_deref(),
            existing.lyricist.as_deref(),
        ),
        (
            "arranger",
            req.fields.arranger.as_deref(),
            existing.arranger.as_deref(),
        ),
    ];
    for (name, incoming, current) in ext_pairs {
        if let Some(val) = incoming.map(str::trim).filter(|s| !s.is_empty()) {
            let current_empty = current.map(str::trim).is_none_or(str::is_empty);
            if overwrite || current_empty {
                extended_set_fields.insert(name.to_string(), val.to_string());
                match name {
                    "language" => patch.language = Some(val.to_string()),
                    "grouping" => patch.grouping = Some(val.to_string()),
                    "comment" => patch.comment = Some(val.to_string()),
                    "composer" => patch.composer = Some(val.to_string()),
                    "lyricist" => patch.lyricist = Some(val.to_string()),
                    "arranger" => patch.arranger = Some(val.to_string()),
                    _ => {}
                }
                applied_fields.push(name.to_string());
            } else {
                skipped_fields.push(name.to_string());
            }
        }
    }

    let allow_overlay_fallback = req.allow_overlay_fallback.unwrap_or(true);
    let mut storage_mode = None;
    let mut used_overlay_fallback = false;

    let has_tag_patch = patch.title.is_some()
        || patch.artist.is_some()
        || patch.album.is_some()
        || patch.album_artist.is_some()
        || patch.genre.is_some()
        || patch.track_no.is_some()
        || patch.disc_no.is_some()
        || !extended_set_fields.is_empty();

    if has_tag_patch {
        let saved = library
            .update_song_tags_with_policy(
                req.song_id,
                &patch,
                req.metadata_strategy,
                allow_overlay_fallback,
            )
            .await?;
        storage_mode = Some(saved.storage_mode);
        used_overlay_fallback |= saved.used_overlay_fallback;

        if !extended_set_fields.is_empty() {
            let _ = modify_library_songs(
                library.settings(),
                &ModifySongsRequest {
                    song_ids: Some(vec![req.song_id]),
                    set_fields: extended_set_fields,
                    dry_run: false,
                    embed: false,
                    ..Default::default()
                },
            )
            .await?;
        }
    }

    // 决定是否写入封面与歌词
    let mut cover_base64_to_save: Option<String> = None;
    let mut cover_mime_to_save: Option<String> = req.cover_mime.clone();
    if req.apply_cover {
        if overwrite || !existing.has_cover {
            if let Some(data_url) = req
                .cover_data_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                cover_base64_to_save = Some(data_url.to_string());
            } else if let Some(cover_url) = req
                .cover_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let pid = req.cover_plugin_id.as_deref().ok_or_else(|| {
                    MeloError::Message("cover_plugin_id_required_for_cover_url".to_string())
                })?;
                let bridge = registry
                    .http_bridge_for(pid)
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                let img = bridge
                    .fetch_image_bytes(cover_url, 10 * 1024 * 1024)
                    .await
                    .map_err(|err| MeloError::Message(err.to_string()))?;
                cover_mime_to_save = Some(img.mime.clone());
                cover_base64_to_save = Some(format!(
                    "data:{};base64,{}",
                    img.mime,
                    base64::engine::general_purpose::STANDARD.encode(&img.bytes)
                ));
            }
        } else {
            skipped_fields.push("cover".to_string());
        }
    }

    let mut lyrics_to_save: Option<String> = None;
    if req.apply_lyrics
        && let Some(raw_lyrics) = req
            .lyrics_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        if overwrite || !existing.has_lyrics {
            lyrics_to_save = Some(raw_lyrics.to_string());
        } else {
            skipped_fields.push("lyrics".to_string());
        }
    }

    let mut cover_saved = false;
    let mut lyrics_saved = false;

    if cover_base64_to_save.is_some() || lyrics_to_save.is_some() {
        let edit_policy = library.repository().get_edit_policy().await?;
        let cover_target = req
            .cover_target
            .unwrap_or_else(|| AssetSaveTarget::from(edit_policy.cover_save_strategy));
        let lyrics_target = req
            .lyrics_target
            .unwrap_or_else(|| AssetSaveTarget::from(edit_policy.lyrics_save_strategy));

        let assets_res = save_song_assets(
            library,
            req.song_id,
            SaveSongAssetsInput {
                target: AssetSaveTarget::Follow,
                lyrics_target: Some(lyrics_target),
                cover_target: Some(cover_target),
                allow_overlay_fallback,
                lyrics: lyrics_to_save.clone(),
                lyrics_format: req.lyrics_format.clone(),
                cover_base64: cover_base64_to_save.clone(),
                cover_mime: cover_mime_to_save,
                cover_scope: SaveCoverScope::default(),
            },
        )
        .await?;
        cover_saved = cover_base64_to_save.is_some();
        lyrics_saved = lyrics_to_save.is_some();
        if cover_saved {
            applied_fields.push("cover".to_string());
        }
        if lyrics_saved {
            applied_fields.push("lyrics".to_string());
        }
        used_overlay_fallback |= assets_res.used_overlay_fallback;
    }

    Ok(ScrapeApplyResponse {
        song_id: req.song_id,
        applied_fields,
        skipped_fields,
        cover_saved,
        lyrics_saved,
        storage_mode,
        used_overlay_fallback,
    })
}

/// 扫描曲库中缺失封面、歌词或核心标签的候选取目，供批量补全工作台勾选。
///
/// # 参数
/// - `settings`：全局配置
/// - `req`：筛选条件
///
/// # 返回值
/// - `MeloResult<ScrapeBatchCandidatesResponse>`：匹配总数与候选取目列表
pub async fn scrape_batch_candidates(
    settings: &Settings,
    req: &ScrapeBatchCandidatesRequest,
) -> MeloResult<ScrapeBatchCandidatesResponse> {
    let pool = connect(settings).await?;
    let limit = i64::from(req.limit.unwrap_or(50).clamp(1, 200));

    let any_flag = req.missing_cover || req.missing_lyrics || req.missing_tags;
    let check_cover: i64 = if !any_flag || req.missing_cover { 1 } else { 0 };
    let check_lyrics: i64 = if !any_flag || req.missing_lyrics {
        1
    } else {
        0
    };
    let check_tags: i64 = if !any_flag || req.missing_tags { 1 } else { 0 };

    let query_pattern = req
        .query
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", escape_like_pattern(s)));
    let has_query: i64 = if query_pattern.is_some() { 1 } else { 0 };
    let bound_pattern = query_pattern.unwrap_or_default();

    let count_row = sqlx::query(
        "SELECT COUNT(*) AS cnt
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         WHERE (
             (? = 1 AND NOT EXISTS (
                 SELECT 1 FROM artwork_refs ar
                 WHERE (ar.owner_kind = 'song' AND ar.owner_id = s.id)
                    OR (s.album_id IS NOT NULL AND ar.owner_kind = 'album' AND ar.owner_id = s.album_id)
             ))
             OR (? = 1 AND (s.lyrics IS NULL OR TRIM(s.lyrics) = ''))
             OR (? = 1 AND (
                 a.name IS NULL OR TRIM(a.name) = ''
                 OR al.title IS NULL OR TRIM(al.title) = ''
                 OR s.genre IS NULL OR TRIM(s.genre) = ''
                 OR s.year IS NULL OR s.year <= 0
             ))
         )
         AND (
             ? = 0
             OR s.title LIKE ? ESCAPE '\\'
             OR IFNULL(a.name, '') LIKE ? ESCAPE '\\'
             OR IFNULL(al.title, '') LIKE ? ESCAPE '\\'
         )",
    )
    .bind(check_cover)
    .bind(check_lyrics)
    .bind(check_tags)
    .bind(has_query)
    .bind(&bound_pattern)
    .bind(&bound_pattern)
    .bind(&bound_pattern)
    .fetch_one(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    let total_matching = count_row
        .try_get::<i64, _>("cnt")
        .map_err(|err| MeloError::Message(err.to_string()))?
        .max(0) as u64;

    let rows = sqlx::query(
        "SELECT s.id,
                s.title,
                a.name AS artist,
                al.title AS album,
                s.year,
                s.genre,
                s.duration_seconds,
                CASE WHEN EXISTS (
                    SELECT 1 FROM artwork_refs ar
                    WHERE (ar.owner_kind = 'song' AND ar.owner_id = s.id)
                       OR (s.album_id IS NOT NULL AND ar.owner_kind = 'album' AND ar.owner_id = s.album_id)
                ) THEN 0 ELSE 1 END AS missing_cover,
                CASE WHEN s.lyrics IS NULL OR TRIM(s.lyrics) = '' THEN 1 ELSE 0 END AS missing_lyrics
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         WHERE (
             (? = 1 AND NOT EXISTS (
                 SELECT 1 FROM artwork_refs ar
                 WHERE (ar.owner_kind = 'song' AND ar.owner_id = s.id)
                    OR (s.album_id IS NOT NULL AND ar.owner_kind = 'album' AND ar.owner_id = s.album_id)
             ))
             OR (? = 1 AND (s.lyrics IS NULL OR TRIM(s.lyrics) = ''))
             OR (? = 1 AND (
                 a.name IS NULL OR TRIM(a.name) = ''
                 OR al.title IS NULL OR TRIM(al.title) = ''
                 OR s.genre IS NULL OR TRIM(s.genre) = ''
                 OR s.year IS NULL OR s.year <= 0
             ))
         )
         AND (
             ? = 0
             OR s.title LIKE ? ESCAPE '\\'
             OR IFNULL(a.name, '') LIKE ? ESCAPE '\\'
             OR IFNULL(al.title, '') LIKE ? ESCAPE '\\'
         )
         ORDER BY s.added_at DESC, s.id DESC
         LIMIT ?",
    )
    .bind(check_cover)
    .bind(check_lyrics)
    .bind(check_tags)
    .bind(has_query)
    .bind(&bound_pattern)
    .bind(&bound_pattern)
    .bind(&bound_pattern)
    .bind(limit)
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let song_id: i64 = row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let title: String = row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let artist: Option<String> = row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let album: Option<String> = row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let year: Option<i32> = row
            .try_get::<Option<i64>, _>("year")
            .map_err(|err| MeloError::Message(err.to_string()))?
            .and_then(|v| i32::try_from(v).ok());
        let genre: Option<String> = row
            .try_get("genre")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let duration_seconds: Option<f64> = row
            .try_get("duration_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let missing_cover: i64 = row
            .try_get("missing_cover")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let missing_lyrics: i64 = row
            .try_get("missing_lyrics")
            .map_err(|err| MeloError::Message(err.to_string()))?;

        let mut missing_tag_fields = Vec::new();
        if artist.as_deref().map(str::trim).is_none_or(str::is_empty) {
            missing_tag_fields.push("artist".to_string());
        }
        if album.as_deref().map(str::trim).is_none_or(str::is_empty) {
            missing_tag_fields.push("album".to_string());
        }
        if genre.as_deref().map(str::trim).is_none_or(str::is_empty) {
            missing_tag_fields.push("genre".to_string());
        }
        if year.is_none_or(|v| v <= 0) {
            missing_tag_fields.push("year".to_string());
        }

        items.push(ScrapeBatchSongSummary {
            song_id,
            title,
            artist,
            album,
            year,
            genre,
            duration_seconds,
            missing_cover: missing_cover != 0,
            missing_lyrics: missing_lyrics != 0,
            missing_tag_fields,
        });
    }

    Ok(ScrapeBatchCandidatesResponse {
        total_matching,
        items,
    })
}

/// 批量限速并发匹配选中的歌曲并计算 `only_empty` Diff 预览（单批上限 50 首，并发度 2）。
///
/// # 参数
/// - `library`：媒体库服务
/// - `registry`：插件注册表
/// - `req`：批量预览请求
///
/// # 返回值
/// - `MeloResult<ScrapeBatchPreviewResponse>`：逐曲匹配候选与待补全字段清单
pub async fn scrape_batch_preview(
    library: &LibraryService,
    registry: &PluginRegistry,
    req: &ScrapeBatchPreviewRequest,
) -> MeloResult<ScrapeBatchPreviewResponse> {
    let song_ids: Vec<i64> = req.song_ids.iter().copied().take(50).collect();
    let fetch_lyrics = req.fetch_lyrics.unwrap_or(true);
    let fetch_cover = req.fetch_cover.unwrap_or(true);
    let settings = library.settings().clone();
    let plugin_ids = req.plugin_ids.clone();

    let items: Vec<ScrapeBatchPreviewItem> = stream::iter(song_ids)
        .map(|song_id| {
            let settings = settings.clone();
            let plugin_ids = plugin_ids.clone();
            async move {
                let existing = match load_existing_song_fields(&settings, song_id).await {
                    Ok(v) => v,
                    Err(err) => {
                        return ScrapeBatchPreviewItem {
                            song_id,
                            title: format!("#{song_id}"),
                            artist: None,
                            album: None,
                            best_candidate: None,
                            best_lyrics: None,
                            cover_preview_data_url: None,
                            cover_width: None,
                            cover_height: None,
                            would_fill_fields: Vec::new(),
                            error: Some(err.to_string()),
                        };
                    }
                };

                let search_res = scrape_search(
                    registry,
                    &ScrapeSearchRequest {
                        title: existing.title.clone(),
                        artist: existing.artist.clone(),
                        album: existing.album.clone(),
                        duration_seconds: existing.duration_seconds,
                        file_name_hint: None,
                        plugin_ids,
                    },
                )
                .await;

                let best_candidate = match search_res {
                    Ok(resp) => resp.candidates.into_iter().next(),
                    Err(err) => {
                        return ScrapeBatchPreviewItem {
                            song_id,
                            title: existing.title,
                            artist: existing.artist,
                            album: existing.album,
                            best_candidate: None,
                            best_lyrics: None,
                            cover_preview_data_url: None,
                            cover_width: None,
                            cover_height: None,
                            would_fill_fields: Vec::new(),
                            error: Some(err.to_string()),
                        };
                    }
                };

                let Some(best) = best_candidate else {
                    return ScrapeBatchPreviewItem {
                        song_id,
                        title: existing.title,
                        artist: existing.artist,
                        album: existing.album,
                        best_candidate: None,
                        best_lyrics: None,
                        cover_preview_data_url: None,
                        cover_width: None,
                        cover_height: None,
                        would_fill_fields: Vec::new(),
                        error: Some("no_matching_candidate".to_string()),
                    };
                };

                let mut best_lyrics = None;
                let mut cover_preview_data_url = None;
                let mut cover_width = best.candidate.cover_width;
                let mut cover_height = best.candidate.cover_height;

                if (fetch_lyrics || fetch_cover)
                    && let Ok(resolved) = scrape_resolve(
                        registry,
                        &ScrapeResolveRequest {
                            plugin_id: best.plugin_id.clone(),
                            external_id: best.candidate.external_id.clone(),
                            title: best
                                .candidate
                                .title
                                .clone()
                                .unwrap_or_else(|| existing.title.clone()),
                            artist: best
                                .candidate
                                .artist
                                .clone()
                                .or_else(|| existing.artist.clone()),
                            album: best
                                .candidate
                                .album
                                .clone()
                                .or_else(|| existing.album.clone()),
                            duration_seconds: best
                                .candidate
                                .duration_seconds
                                .or(existing.duration_seconds),
                            cover_url: best.candidate.cover_url.clone(),
                            fetch_cover: Some(fetch_cover && !existing.has_cover),
                            lyrics_plugin_id: None,
                            prefer_verbatim: Some(true),
                        },
                    )
                    .await
                {
                    if fetch_lyrics {
                        best_lyrics = resolved.lyrics_candidates.into_iter().next();
                    }
                    if resolved.cover_preview_data_url.is_some() {
                        cover_preview_data_url = resolved.cover_preview_data_url;
                        cover_width = resolved.cover_width.or(cover_width);
                        cover_height = resolved.cover_height.or(cover_height);
                    }
                }

                let would_fill_fields =
                    compute_would_fill_fields(&existing, &best.candidate, best_lyrics.as_ref());

                ScrapeBatchPreviewItem {
                    song_id,
                    title: existing.title,
                    artist: existing.artist,
                    album: existing.album,
                    best_candidate: Some(best),
                    best_lyrics,
                    cover_preview_data_url,
                    cover_width,
                    cover_height,
                    would_fill_fields,
                    error: None,
                }
            }
        })
        .buffer_unordered(2)
        .collect()
        .await;

    Ok(ScrapeBatchPreviewResponse { items })
}

struct ExistingSongFields {
    title: String,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
    genre: Option<String>,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    year: Option<i64>,
    bpm: Option<i64>,
    duration_seconds: Option<f64>,
    language: Option<String>,
    grouping: Option<String>,
    comment: Option<String>,
    composer: Option<String>,
    lyricist: Option<String>,
    arranger: Option<String>,
    has_cover: bool,
    has_lyrics: bool,
}

async fn load_existing_song_fields(
    settings: &Settings,
    song_id: i64,
) -> MeloResult<ExistingSongFields> {
    let pool = connect(settings).await?;
    let row = sqlx::query(
        "SELECT s.title,
                a.name AS artist,
                al.title AS album,
                aa.name AS album_artist,
                s.genre,
                s.track_no,
                s.disc_no,
                s.year,
                s.bpm,
                s.duration_seconds,
                s.language,
                s.grouping,
                s.comment,
                s.composer,
                s.lyricist,
                s.arranger,
                CASE WHEN EXISTS (
                    SELECT 1 FROM artwork_refs ar
                    WHERE (ar.owner_kind = 'song' AND ar.owner_id = s.id)
                       OR (s.album_id IS NOT NULL AND ar.owner_kind = 'album' AND ar.owner_id = s.album_id)
                ) THEN 1 ELSE 0 END AS has_cover,
                CASE WHEN s.lyrics IS NOT NULL AND TRIM(s.lyrics) != '' THEN 1 ELSE 0 END AS has_lyrics
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         LEFT JOIN artists aa ON aa.id = al.album_artist_id
         WHERE s.id = ?",
    )
    .bind(song_id)
    .fetch_optional(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?
    .ok_or(MeloError::SongNotFound(song_id))?;

    Ok(ExistingSongFields {
        title: row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        artist: row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        album: row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        album_artist: row
            .try_get("album_artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        genre: row
            .try_get("genre")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        track_no: row
            .try_get("track_no")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        disc_no: row
            .try_get("disc_no")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        year: row
            .try_get("year")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        bpm: row
            .try_get("bpm")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        duration_seconds: row
            .try_get("duration_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        language: row
            .try_get("language")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        grouping: row
            .try_get("grouping")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        comment: row
            .try_get("comment")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        composer: row
            .try_get("composer")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        lyricist: row
            .try_get("lyricist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        arranger: row
            .try_get("arranger")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        has_cover: row
            .try_get::<i64, _>("has_cover")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        has_lyrics: row
            .try_get::<i64, _>("has_lyrics")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
    })
}

fn apply_opt_str_field(
    name: &str,
    incoming: Option<&str>,
    current: Option<&str>,
    overwrite: bool,
    target: &mut Option<String>,
    applied: &mut Vec<String>,
    skipped: &mut Vec<String>,
) {
    let Some(val) = incoming.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    let current_empty = current.map(str::trim).is_none_or(str::is_empty);
    if overwrite || current_empty {
        *target = Some(val.to_string());
        applied.push(name.to_string());
    } else {
        skipped.push(name.to_string());
    }
}

fn compute_would_fill_fields(
    existing: &ExistingSongFields,
    cand: &PluginMetadataCandidate,
    lyrics: Option<&PluginLyricsCandidate>,
) -> Vec<String> {
    let mut fills = Vec::new();
    let is_empty = |v: Option<&str>| v.map(str::trim).is_none_or(str::is_empty);
    let has_val = |v: Option<&str>| v.map(str::trim).is_some_and(|s| !s.is_empty());

    if is_empty(existing.artist.as_deref()) && has_val(cand.artist.as_deref()) {
        fills.push("artist".to_string());
    }
    if is_empty(existing.album.as_deref()) && has_val(cand.album.as_deref()) {
        fills.push("album".to_string());
    }
    if is_empty(existing.genre.as_deref()) && has_val(cand.genre.as_deref()) {
        fills.push("genre".to_string());
    }
    if existing.year.is_none_or(|v| v <= 0) && cand.year.is_some_and(|v| v > 0) {
        fills.push("year".to_string());
    }
    if existing.track_no.is_none_or(|v| v <= 0) && cand.track_number.is_some_and(|v| v > 0) {
        fills.push("track_number".to_string());
    }
    if !existing.has_cover && has_val(cand.cover_url.as_deref()) {
        fills.push("cover".to_string());
    }
    let has_lyrics_cand = lyrics.is_some_and(|l| {
        has_val(l.verbatim_lyrics.as_deref())
            || has_val(l.synced_lyrics.as_deref())
            || has_val(l.plain_lyrics.as_deref())
    }) || has_val(cand.lyrics_lrc.as_deref());
    if !existing.has_lyrics && has_lyrics_cand {
        fills.push("lyrics".to_string());
    }
    fills
}

/// 计算元数据候选与待刮削曲目的归一化综合匹配得分（`0.0..=1.0`）。
///
/// # 参数
/// - `req`：查询条件（标题/艺人/专辑/时长）
/// - `cand`：单条候选元数据
///
/// # 返回值
/// - `f32`：归一化匹配分（越高越吻合）
pub(crate) fn compute_match_score(
    req: &ScrapeSearchRequest,
    cand: &PluginMetadataCandidate,
) -> f32 {
    let mut weighted_sum = 0.0_f32;
    let mut weight_total = 0.0_f32;

    if let Some(cand_title) = cand.title.as_deref() {
        weighted_sum += 0.50 * text_similarity(&req.title, cand_title);
        weight_total += 0.50;
    }
    if let Some(req_artist) = req.artist.as_deref().filter(|s| !s.trim().is_empty())
        && let Some(cand_artist) = cand.artist.as_deref()
    {
        weighted_sum += 0.25 * text_similarity(req_artist, cand_artist);
        weight_total += 0.25;
    }
    if let Some(req_album) = req.album.as_deref().filter(|s| !s.trim().is_empty())
        && let Some(cand_album) = cand.album.as_deref()
    {
        weighted_sum += 0.10 * text_similarity(req_album, cand_album);
        weight_total += 0.10;
    }
    if let (Some(req_dur), Some(cand_dur)) = (req.duration_seconds, cand.duration_seconds)
        && req_dur > 0.0
        && cand_dur > 0.0
    {
        let diff = (req_dur - cand_dur).abs();
        let dur_score = if diff <= 2.0 {
            1.0
        } else if diff <= 5.0 {
            0.85
        } else if diff <= 15.0 {
            0.5
        } else {
            0.1
        };
        weighted_sum += 0.15 * dur_score;
        weight_total += 0.15;
    }

    let heuristic = if weight_total > 0.0 {
        (weighted_sum / weight_total).clamp(0.0, 1.0)
    } else {
        0.5
    };

    let mut score = match cand.confidence {
        Some(plugin_conf) if plugin_conf.is_finite() => {
            (0.75 * heuristic + 0.25 * plugin_conf.clamp(0.0, 1.0)).clamp(0.0, 1.0)
        }
        _ => heuristic,
    };

    // 版本冲突护栏：原曲与 Live/Remix/翻唱/伴奏 等变体错配时施加显著扣分，降低误排首位风险。
    if let Some(cand_title) = cand.title.as_deref()
        && has_version_conflict(&req.title, cand_title)
    {
        score = (score - 0.25).clamp(0.0, 1.0);
    }

    score
}

/// 自动刮削置信度与安全护栏判定结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoScrapeVerdict {
    /// 证据充分且无版本冲突，允许按 `only_empty` 自动落盘。
    AutoApply,
    /// 命中潜在候选但置信度不足、缺乏交叉印证或存在版本冲突，进入人工待复核队列。
    NeedsReview {
        /// 降级原因代码（如 `version_conflict` / `insufficient_corroboration` / `medium_confidence`）。
        reason: String,
    },
    /// 无可靠匹配，写入负缓存并进入冷却期。
    NoMatch {
        /// 未命中原因代码。
        reason: String,
    },
}

/// 提取曲目标题中的版本变体标签集合（Live / Remix / Cover / Instrumental / Acoustic / Demo）。
fn extract_version_tags(title: &str) -> std::collections::BTreeSet<&'static str> {
    let lower = title.to_lowercase();
    let mut tags = std::collections::BTreeSet::new();

    let has_ascii_word = |haystack: &str, needle: &str| {
        haystack
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == needle)
    };

    if has_ascii_word(&lower, "live")
        || lower.contains("现场")
        || lower.contains("演唱会")
        || lower.contains("concert")
    {
        tags.insert("live");
    }
    if has_ascii_word(&lower, "remix")
        || has_ascii_word(&lower, "dj")
        || lower.contains("电音版")
        || lower.contains("混音")
    {
        tags.insert("remix");
    }
    if has_ascii_word(&lower, "cover") || lower.contains("翻唱") {
        tags.insert("cover");
    }
    if has_ascii_word(&lower, "instrumental")
        || has_ascii_word(&lower, "karaoke")
        || lower.contains("off vocal")
        || lower.contains("伴奏")
        || lower.contains("纯音乐")
        || lower.contains("无人声")
    {
        tags.insert("instrumental");
    }
    if has_ascii_word(&lower, "acoustic") || lower.contains("不插电") {
        tags.insert("acoustic");
    }
    if has_ascii_word(&lower, "demo") || lower.contains("小样") {
        tags.insert("demo");
    }
    tags
}

/// 判断待刮削曲目与候选曲目之间是否存在版本变体冲突（例如原曲 vs Live/Remix/翻唱/伴奏）。
///
/// # 参数
/// - `req_title`：本地曲目标题
/// - `cand_title`：候选曲目标题
///
/// # 返回值
/// - `bool`：存在版本冲突时返回 `true`
pub fn has_version_conflict(req_title: &str, cand_title: &str) -> bool {
    extract_version_tags(req_title) != extract_version_tags(cand_title)
}

/// L1 启发式纯音乐识别（配合插件 `instrumental: true` 信号与用户显式标记使用）。
///
/// # 参数
/// - `title`：曲目标题
/// - `genre`：可选流派
///
/// # 返回值
/// - `bool`：疑似纯音乐/伴奏/器乐时返回 `true`
pub fn is_instrumental_by_heuristic(title: &str, genre: Option<&str>) -> bool {
    if extract_version_tags(title).contains("instrumental") {
        return true;
    }
    let Some(genre_text) = genre.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let lower = genre_text.to_lowercase();
    lower.contains("instrumental")
        || lower.contains("纯音乐")
        || lower.contains("伴奏")
        || lower.contains("器乐")
        || lower.contains("piano solo")
        || lower.contains("bgm")
}

/// 根据证据充分性门槛与版本冲突护栏，判定单条候选是否允许自动落盘。
///
/// 规则：
/// - 存在版本冲突（原曲 vs Live/Remix/翻唱/伴奏等）：绝不自动落盘；
/// - 仅凭单一标题命中（无艺人印证且无时长 ≤ 3s 印证）：绝不自动落盘，降级至待复核；
/// - `match_score >= 0.85` + 标题吻合 `>= 0.82` + 至少满足艺人或时长交叉印证：允许 `AutoApply`；
/// - `0.55 <= match_score < 0.85` 或被护栏降级：进入 `NeedsReview`；
/// - 其余情况：返回 `NoMatch`。
///
/// # 参数
/// - `req`：待刮削曲目的查询信息
/// - `item`：排名首位的聚合候选
///
/// # 返回值
/// - `AutoScrapeVerdict`：自动刮削决策结果
pub fn evaluate_auto_scrape_decision(
    req: &ScrapeSearchRequest,
    item: &ScrapeMetadataItem,
) -> AutoScrapeVerdict {
    let cand = &item.candidate;
    let score = item.match_score;

    let title_sim = cand
        .title
        .as_deref()
        .map(|t| text_similarity(&req.title, t))
        .unwrap_or(0.0);

    let version_conflict = cand
        .title
        .as_deref()
        .is_some_and(|t| has_version_conflict(&req.title, t));

    if version_conflict {
        if title_sim >= 0.65 && score >= 0.35 {
            return AutoScrapeVerdict::NeedsReview {
                reason: "version_conflict".to_string(),
            };
        }
        return AutoScrapeVerdict::NoMatch {
            reason: "version_conflict_low_score".to_string(),
        };
    }

    if score < 0.55 || title_sim < 0.60 {
        return AutoScrapeVerdict::NoMatch {
            reason: "low_confidence".to_string(),
        };
    }

    let artist_corroborated = match (
        req.artist
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        cand.artist
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    ) {
        (Some(a), Some(b)) => text_similarity(a, b) >= 0.72,
        _ => false,
    };

    let duration_corroborated = match (req.duration_seconds, cand.duration_seconds) {
        (Some(a), Some(b)) if a > 0.0 && b > 0.0 => (a - b).abs() <= 3.0,
        _ => false,
    };

    if !artist_corroborated && !duration_corroborated {
        return AutoScrapeVerdict::NeedsReview {
            reason: "insufficient_corroboration".to_string(),
        };
    }

    if score >= 0.85 && title_sim >= 0.82 {
        AutoScrapeVerdict::AutoApply
    } else {
        AutoScrapeVerdict::NeedsReview {
            reason: "medium_confidence".to_string(),
        }
    }
}

fn normalize_match_text(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn text_similarity(a: &str, b: &str) -> f32 {
    let na = normalize_match_text(a);
    let nb = normalize_match_text(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    if na.contains(&nb) || nb.contains(&na) {
        let min_len = na.chars().count().min(nb.chars().count()) as f32;
        let max_len = na.chars().count().max(nb.chars().count()) as f32;
        return (0.65 + 0.30 * (min_len / max_len)).clamp(0.0, 0.95);
    }
    // 字符集合 Jaccard 兜底（兼容中日英混合标题）
    let set_a: std::collections::HashSet<char> = na.chars().collect();
    let set_b: std::collections::HashSet<char> = nb.chars().collect();
    let inter = set_a.intersection(&set_b).count() as f32;
    let union = set_a.union(&set_b).count() as f32;
    if union <= 0.0 {
        0.0
    } else {
        (inter / union).clamp(0.0, 0.85)
    }
}

fn escape_like_pattern(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

#[cfg(test)]
mod tests;
