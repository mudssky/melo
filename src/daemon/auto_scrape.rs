//! 基于 JobLoom 的自动刮削与一键批量刮削执行引擎。
//!
//! 职责边界：
//! - 注册限速消费处理器 `auto_scrape_song`（队列 `auto_scrape`，并发 1、最小启动间隔 1.5s，避免触发音乐平台风控）；
//! - 注册定时巡检任务 `auto_scrape_enqueue`（仅扫描 `library_roots.auto_scrape_enabled = 1` 且满足 `auto_scrape_imported_after` 的曲目）；
//! - 提供歌单 / 专辑 / 目录 / 歌曲多选一键提交 JobLoom `Batch Run` 的入口；
//! - 提供播放时 `Priority::URGENT` 去重原地提权插队（严格遵守目录开关，未开启目录绝不触发）；
//! - 提供人工复核列表查询与单曲刮削状态操作（标记纯音乐、忽略并锁定、解锁、立即重试）。

use std::collections::BTreeSet;
use std::path::Path;

use jobloom::{
    ExecutionResult, JobOptions, Priority, RateLimitPolicy, RetryPolicy, ScheduleDef,
    SubmitRunItem, SubmitRunRequest,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};
use utoipa::ToSchema;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;
use crate::domain::library::repository::LibraryRepository;
use crate::domain::library::service::LibraryService;
use crate::domain::plugin::PluginRegistry;
use crate::domain::plugin::scrape::{
    self, AutoScrapeVerdict, ScrapeApplyFields, ScrapeApplyMode, ScrapeApplyRequest,
    ScrapeMetadataItem, ScrapeResolveRequest, ScrapeSearchRequest,
};

/// 自动刮削专用 JobLoom 队列名（与默认队列隔离，配合 `fair_queues` 防止队头阻塞）。
pub const AUTO_SCRAPE_QUEUE: &str = "auto_scrape";

/// 单曲自动刮削 Job 类型名。
pub const JOB_AUTO_SCRAPE_SONG: &str = "auto_scrape_song";

/// 自动刮削定期巡检 Schedule ID。
pub const SCHEDULE_AUTO_SCRAPE_ENQUEUE_ID: &str = "auto_scrape_enqueue";

/// 定期巡检周期（秒）：每 30 分钟检查一次开启自动刮削的目录。
const AUTO_SCRAPE_ENQUEUE_INTERVAL_SECS: u64 = 1800;

/// 单次定时巡检最多入队曲目数（温和背压）。
const MAX_ENQUEUE_PER_TICK: i64 = 100;

/// 单次批量刮削 Batch Run 上限曲目数。
const MAX_BATCH_RUN_SONGS: usize = 500;

/// 连续未命中（`no_match`）后的负缓存冷却天数。
const NO_MATCH_COOLDOWN_DAYS: i64 = 30;

/// `auto_scrape_song` 队列载荷。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoScrapeJobPayload {
    /// 目标歌曲 ID。
    pub song_id: i64,
    /// 触发来源（`auto` / `batch` / `play_urgent` / `retry_now`）。
    pub trigger: String,
    /// 是否忽略人工锁定（仅手动强制重跑时为 true）。
    #[serde(default)]
    pub force_unlocked: bool,
}

/// 缓存在 `songs.auto_scrape_review_json` 中的待复核候选摘要。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AutoScrapeReviewCandidate {
    /// 来源插件 ID。
    pub plugin_id: String,
    /// 来源插件展示名称。
    pub plugin_name: String,
    /// 宿主机归一化综合匹配分（`0.0..=1.0`）。
    pub match_score: f32,
    /// 降级至待复核的原因代码（`version_conflict` / `insufficient_corroboration` / `medium_confidence`）。
    pub reason: String,
    /// 候选外部曲目 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    /// 候选标题。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 候选艺人。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 候选专辑。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 候选年份。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// 候选流派。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
    /// 候选封面链接。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
}

/// 待人工复核曲目条目。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AutoScrapeReviewItem {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 本地标题。
    pub title: String,
    /// 本地艺人。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// 本地专辑。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// 曲目时长（秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    /// 当前自动刮削状态（`needs_review`）。
    pub auto_scrape_status: String,
    /// 是否已标记为纯音乐。
    pub is_instrumental: bool,
    /// 最近刮削时间（RFC3339）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_scraped_at: Option<String>,
    /// 命中的最佳候选及降级原因。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<AutoScrapeReviewCandidate>,
}

/// 待人工复核列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AutoScrapeReviewListResponse {
    /// 待复核总数。
    pub total: u64,
    /// 本页条目列表。
    pub items: Vec<AutoScrapeReviewItem>,
}

/// 提交一键批量刮削 JobLoom Batch Run 请求体（支持歌单 / 专辑 / 目录 / 显式多选歌曲）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SubmitAutoScrapeBatchRequest {
    /// 显式多选歌曲 ID 列表。
    #[serde(default)]
    pub song_ids: Vec<i64>,
    /// 歌单名称（支持静态/智能/文件夹歌单）。
    #[serde(default)]
    pub playlist_name: Option<String>,
    /// 专辑 ID。
    #[serde(default)]
    pub album_id: Option<i64>,
    /// 曲库根目录 ID。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 是否包含已被人工锁定的曲目（默认 false）。
    #[serde(default)]
    pub include_locked: bool,
}

/// 提交一键批量刮削 JobLoom Batch Run 响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SubmitAutoScrapeBatchResponse {
    /// JobLoom 创建的批次 Run ID（当全部曲目均已完整或锁定时为 `None`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// 实际进入批次的待刮削曲目数。
    pub total_items: usize,
    /// 因人工锁定（`scrape_locked = 1`）跳过的曲目数。
    pub skipped_locked: usize,
    /// 因元数据/封面/歌词均已完整（或纯音乐完整）跳过的曲目数。
    pub skipped_complete: usize,
}

/// 单曲自动刮削状态操作动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SongScrapeAction {
    /// 一键标记为纯音乐（后续自动刮削跳过歌词补全）。
    MarkInstrumental,
    /// 取消纯音乐标记。
    UnmarkInstrumental,
    /// 忽略当前待复核项并永久锁定，不再自动刮削。
    DismissReview,
    /// 解锁人工锁定，允许后续自动/批量刮削重新处理。
    Unlock,
    /// 清除冷却并立刻以高优先级入队重刮。
    RetryNow,
}

/// 更新单曲自动刮削状态请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateSongScrapeStateRequest {
    /// 待执行的状态动作。
    pub action: SongScrapeAction,
}

/// 更新单曲自动刮削状态响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateSongScrapeStateResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 更新后的自动刮削状态。
    pub auto_scrape_status: String,
    /// 是否处于人工锁定保护态。
    pub scrape_locked: bool,
    /// 是否标记为纯音乐。
    pub is_instrumental: bool,
    /// 若触发了 `retry_now`，返回对应的 JobLoom 任务 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enqueued_job_id: Option<String>,
}

struct SongScrapeSnapshot {
    song_id: i64,
    path: String,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    genre: Option<String>,
    year: Option<i64>,
    duration_seconds: Option<f64>,
    has_cover: bool,
    has_lyrics: bool,
    scrape_locked: bool,
    is_instrumental: bool,
    auto_scrape_status: String,
    last_scraped_at: Option<String>,
    created_at: String,
}

impl SongScrapeSnapshot {
    fn needs_any_fill(&self) -> bool {
        let missing_cover = !self.has_cover;
        let missing_lyrics = !self.has_lyrics && !self.is_instrumental;
        let missing_tags = self
            .artist
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
            || self
                .album
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
            || self
                .genre
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
            || self.year.is_none_or(|y| y <= 0);
        missing_cover || missing_lyrics || missing_tags
    }

    fn in_no_match_cooldown(&self) -> bool {
        if self.auto_scrape_status != "no_match" {
            return false;
        }
        let Some(ts) = self.last_scraped_at.as_deref() else {
            return false;
        };
        let Ok(parsed) = OffsetDateTime::parse(ts, &Rfc3339) else {
            return false;
        };
        OffsetDateTime::now_utc() - parsed < Duration::days(NO_MATCH_COOLDOWN_DAYS)
    }
}

/// 生成单曲自动刮削的稳定去重键（供普通入队与播放 `URGENT` 原地提权共享）。
pub fn song_dedup_key(song_id: i64) -> String {
    format!("auto_scrape:song:{song_id}")
}

/// 在 `AppState.jobloom` 上注册限速的 `auto_scrape_song` 任务处理器。
///
/// # 参数
/// - `state`：Melo 应用状态
///
/// # 返回值
/// - `MeloResult<()>`：注册结果
pub fn register_auto_scrape_job(state: &AppState) -> MeloResult<()> {
    let library = state.library.clone();
    let plugins = std::sync::Arc::clone(&state.plugins);

    let options = JobOptions {
        retry: RetryPolicy {
            max_attempts: 3,
            ..Default::default()
        },
        rate_limit: Some(RateLimitPolicy {
            resource: "music_scrape_plugins".to_string(),
            max_concurrency: Some(1),
            min_start_interval_ms: Some(1_500),
        }),
        ..Default::default()
    };

    match state.jobloom.register_job_with_options(
        JOB_AUTO_SCRAPE_SONG,
        options,
        move |_ctx, job| {
            let library = library.clone();
            let plugins = std::sync::Arc::clone(&plugins);
            async move {
                let payload: AutoScrapeJobPayload = match job.payload() {
                    Ok(p) => p,
                    Err(err) => {
                        return ExecutionResult::failed(format!("invalid_payload: {err}"));
                    }
                };
                match execute_auto_scrape_song(&library, &plugins, &payload).await {
                    Ok(summary) => ExecutionResult::completed(Some(summary)),
                    Err(err) => {
                        let msg = err.to_string();
                        if msg.contains("rate_limit")
                            || msg.contains("429")
                            || msg.contains("timeout")
                            || msg.contains("timed out")
                        {
                            ExecutionResult::retry(msg, Some(15_000))
                        } else {
                            ExecutionResult::failed(msg)
                        }
                    }
                }
            }
        },
    ) {
        Ok(()) | Err(jobloom::JobLoomError::AlreadyExists(_)) => Ok(()),
        Err(err) => Err(MeloError::Message(format!(
            "jobloom_register_auto_scrape_job_failed: {err}"
        ))),
    }
}

/// 注册 `auto_scrape_enqueue` 定时巡检调度任务（每 30 分钟对开启自动刮削的目录补全入队）。
///
/// # 参数
/// - `state`：Melo 应用状态
///
/// # 返回值
/// - `MeloResult<()>`：注册结果
pub async fn register_auto_scrape_schedule(state: &AppState) -> MeloResult<()> {
    let mut def = ScheduleDef::every(
        SCHEDULE_AUTO_SCRAPE_ENQUEUE_ID,
        AUTO_SCRAPE_ENQUEUE_INTERVAL_SECS,
    );
    def.name = "自动刮削曲库巡检".to_string();
    def.description = Some("扫描已开启自动刮削的曲库目录并将待补全曲目低速入队".to_string());
    def.allow_concurrent = false;

    let library = state.library.clone();
    let loom = state.jobloom.clone();
    let shutdown_rx = state.subscribe_shutdown();

    state
        .jobloom
        .register_schedule(def, move || {
            let library = library.clone();
            let loom = loom.clone();
            let shutdown_rx = shutdown_rx.clone();
            async move {
                if *shutdown_rx.borrow() {
                    return Ok(Some("已跳过：服务正在关闭".to_string()));
                }
                let enqueued = enqueue_eligible_auto_scrape_songs(&library, &loom)
                    .await
                    .map_err(|err| err.to_string())?;
                Ok(Some(format!("enqueued={enqueued}")))
            }
        })
        .await
        .map_err(|err| {
            MeloError::Message(format!(
                "jobloom_register_auto_scrape_schedule_failed: {err}"
            ))
        })?;

    Ok(())
}

/// 扫描全部已启用且勾选了 `auto_scrape_enabled = 1` 的曲库根目录，将待补全曲目批量低速入队。
///
/// # 参数
/// - `library`：媒体库服务
/// - `loom`：JobLoom 实例
///
/// # 返回值
/// - `MeloResult<usize>`：本次入队（含去重命中）曲目数量
pub async fn enqueue_eligible_auto_scrape_songs(
    library: &LibraryService,
    loom: &jobloom::JobLoom,
) -> MeloResult<usize> {
    let roots = library.repository().list_library_roots().await?;
    let enabled_roots: Vec<_> = roots
        .into_iter()
        .filter(|r| r.enabled && r.auto_scrape_enabled)
        .collect();
    if enabled_roots.is_empty() {
        return Ok(0);
    }

    let pool = connect(library.settings()).await?;
    let cooldown_cutoff = (OffsetDateTime::now_utc() - Duration::days(NO_MATCH_COOLDOWN_DAYS))
        .format(&Rfc3339)
        .unwrap_or_else(|_| crate::core::db::now_text());

    let rows = sqlx::query(
        "SELECT s.id, s.path, s.title, a.name AS artist, al.title AS album,
                s.genre, s.year, s.duration_seconds, s.added_at,
                s.scrape_locked, s.is_instrumental, s.auto_scrape_status, s.last_scraped_at,
                CASE WHEN EXISTS (
                    SELECT 1 FROM artwork_refs ar
                    WHERE (ar.owner_kind = 'song' AND ar.owner_id = s.id)
                       OR (s.album_id IS NOT NULL AND ar.owner_kind = 'album' AND ar.owner_id = s.album_id)
                ) THEN 1 ELSE 0 END AS has_cover,
                CASE WHEN s.lyrics IS NOT NULL AND TRIM(s.lyrics) != '' THEN 1 ELSE 0 END AS has_lyrics
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         WHERE s.scrape_locked = 0
           AND s.auto_scrape_status NOT IN ('applied', 'needs_review', 'instrumental', 'locked')
           AND (s.auto_scrape_status != 'no_match' OR s.last_scraped_at IS NULL OR s.last_scraped_at < ?)
         ORDER BY s.id DESC
         LIMIT ?",
    )
    .bind(&cooldown_cutoff)
    .bind(MAX_ENQUEUE_PER_TICK * 4)
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut count = 0usize;
    for row in rows {
        if count >= MAX_ENQUEUE_PER_TICK as usize {
            break;
        }
        let snap = hydrate_song_scrape_snapshot(&row)?;
        if !snap.needs_any_fill() || snap.in_no_match_cooldown() {
            continue;
        }
        if !matches_any_auto_scrape_root(&snap, &enabled_roots) {
            continue;
        }
        let payload = AutoScrapeJobPayload {
            song_id: snap.song_id,
            trigger: "auto".to_string(),
            force_unlocked: false,
        };
        loom.enqueue(JOB_AUTO_SCRAPE_SONG, payload)
            .map_err(|err| MeloError::Message(err.to_string()))?
            .queue(AUTO_SCRAPE_QUEUE)
            .dedup_key(song_dedup_key(snap.song_id))
            .priority(Priority::NORMAL)
            .send()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        count += 1;
    }

    Ok(count)
}

/// 播放曲目时的 `Priority::URGENT` 原地提权插队钩子。
///
/// 严格边界：
/// - 仅对归属于已启用且勾选了 `auto_scrape_enabled = 1` 目录（且满足 `auto_scrape_imported_after`）的曲目生效；
/// - 未开启自动刮削的已整理目录，严格返回 `Ok(false)`，绝不触发刮削。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：正在播放的歌曲 ID
///
/// # 返回值
/// - `MeloResult<bool>`：触发入队或原地提权时返回 `true`，跳过时返回 `false`
pub async fn enqueue_urgent_on_play_if_eligible(
    state: &AppState,
    song_id: i64,
) -> MeloResult<bool> {
    let roots = state.library.repository().list_library_roots().await?;
    let enabled_roots: Vec<_> = roots
        .into_iter()
        .filter(|r| r.enabled && r.auto_scrape_enabled)
        .collect();
    if enabled_roots.is_empty() {
        return Ok(false);
    }

    let Some(snap) = load_song_scrape_snapshot(state.library.settings(), song_id).await? else {
        return Ok(false);
    };
    if snap.scrape_locked
        || matches!(
            snap.auto_scrape_status.as_str(),
            "applied" | "needs_review" | "instrumental" | "locked"
        )
        || snap.in_no_match_cooldown()
        || !snap.needs_any_fill()
    {
        return Ok(false);
    }
    if !matches_any_auto_scrape_root(&snap, &enabled_roots) {
        return Ok(false);
    }

    let payload = AutoScrapeJobPayload {
        song_id,
        trigger: "play_urgent".to_string(),
        force_unlocked: false,
    };
    state
        .jobloom
        .enqueue(JOB_AUTO_SCRAPE_SONG, payload)
        .map_err(|err| MeloError::Message(err.to_string()))?
        .queue(AUTO_SCRAPE_QUEUE)
        .dedup_key(song_dedup_key(song_id))
        .priority(Priority::URGENT)
        .send()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(true)
}

/// 当用户手动在刮削弹窗或编辑抽屉显式保存后，自动标记人工锁定（后续自动刮削永久跳过）。
///
/// # 参数
/// - `settings`：全局配置
/// - `song_id`：歌曲 ID
///
/// # 返回值
/// - `MeloResult<()>`：更新结果
pub async fn mark_song_manually_locked(settings: &Settings, song_id: i64) -> MeloResult<()> {
    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    sqlx::query(
        "UPDATE songs
         SET scrape_locked = 1,
             auto_scrape_status = 'locked',
             auto_scrape_review_json = NULL,
             last_scraped_at = ?
         WHERE id = ?",
    )
    .bind(&now)
    .bind(song_id)
    .execute(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

/// 提交一键批量刮削 JobLoom `Batch Run`（支持歌单 / 专辑 / 根目录 / 多选歌曲）。
///
/// # 参数
/// - `state`：应用状态
/// - `req`：批量刮削范围请求
///
/// # 返回值
/// - `MeloResult<SubmitAutoScrapeBatchResponse>`：批次 Run ID 与跳过统计
pub async fn submit_batch_run(
    state: &AppState,
    req: &SubmitAutoScrapeBatchRequest,
) -> MeloResult<SubmitAutoScrapeBatchResponse> {
    let mut candidate_ids = Vec::<i64>::new();
    let mut seen = BTreeSet::<i64>::new();
    let mut push_unique = |id: i64| {
        if candidate_ids.len() < MAX_BATCH_RUN_SONGS && seen.insert(id) {
            candidate_ids.push(id);
        }
    };

    for &id in &req.song_ids {
        push_unique(id);
    }

    if let Some(playlist_name) = req
        .playlist_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let songs = state.playlists.preview(playlist_name).await?;
        for song in songs {
            push_unique(song.id);
        }
    }

    if let Some(album_id) = req.album_id {
        let pool = connect(state.library.settings()).await?;
        let ids = sqlx::query_scalar::<_, i64>(
            "SELECT id FROM songs WHERE album_id = ? ORDER BY disc_no ASC, track_no ASC, id ASC",
        )
        .bind(album_id)
        .fetch_all(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
        for id in ids {
            push_unique(id);
        }
    }

    if let Some(root_id) = req.root_id
        && let Some(root) = state.library.repository().get_library_root(root_id).await?
    {
        let fps = state
            .library
            .repository()
            .list_song_fingerprints_under_root(Path::new(&root.path))
            .await?;
        for fp in fps.values() {
            push_unique(fp.song_id);
        }
    }

    if candidate_ids.is_empty() {
        return Ok(SubmitAutoScrapeBatchResponse {
            run_id: None,
            total_items: 0,
            skipped_locked: 0,
            skipped_complete: 0,
        });
    }

    let mut skipped_locked = 0usize;
    let mut skipped_complete = 0usize;
    let mut items = Vec::<SubmitRunItem>::new();

    for song_id in candidate_ids {
        let Some(snap) = load_song_scrape_snapshot(state.library.settings(), song_id).await? else {
            continue;
        };
        if snap.scrape_locked && !req.include_locked {
            skipped_locked += 1;
            continue;
        }
        if !snap.needs_any_fill() {
            skipped_complete += 1;
            continue;
        }
        let payload = AutoScrapeJobPayload {
            song_id,
            trigger: "batch".to_string(),
            force_unlocked: req.include_locked,
        };
        let mut item = SubmitRunItem::new(
            serde_json::to_value(payload).map_err(|err| MeloError::Message(err.to_string()))?,
        );
        item.item_key = Some(format!("song:{song_id}"));
        item.priority = Some(Priority::NORMAL);
        items.push(item);
    }

    if items.is_empty() {
        return Ok(SubmitAutoScrapeBatchResponse {
            run_id: None,
            total_items: 0,
            skipped_locked,
            skipped_complete,
        });
    }

    let total_items = items.len();
    let mut run_req = SubmitRunRequest::new(JOB_AUTO_SCRAPE_SONG, items);
    run_req.queue = AUTO_SCRAPE_QUEUE.to_string();
    run_req.run_concurrency = 1;
    run_req.metadata_json = Some(serde_json::json!({
        "playlist_name": req.playlist_name,
        "album_id": req.album_id,
        "root_id": req.root_id,
        "total_items": total_items,
    }));

    let run = state
        .jobloom
        .submit_run(run_req)
        .await
        .map_err(|err| MeloError::Message(format!("jobloom_submit_run_failed: {err}")))?;

    Ok(SubmitAutoScrapeBatchResponse {
        run_id: Some(run.id),
        total_items,
        skipped_locked,
        skipped_complete,
    })
}

/// 查询当前处于 `needs_review` 状态的待人工复核曲目列表。
///
/// # 参数
/// - `settings`：全局配置
/// - `limit`：返回上限（1..=200）
///
/// # 返回值
/// - `MeloResult<AutoScrapeReviewListResponse>`：总数与待复核条目列表
pub async fn list_review_items(
    settings: &Settings,
    limit: usize,
) -> MeloResult<AutoScrapeReviewListResponse> {
    let pool = connect(settings).await?;
    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM songs WHERE auto_scrape_status = 'needs_review'")
            .fetch_one(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

    let rows = sqlx::query(
        "SELECT s.id, s.title, a.name AS artist, al.title AS album,
                s.duration_seconds, s.auto_scrape_status, s.is_instrumental,
                s.last_scraped_at, s.auto_scrape_review_json
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         WHERE s.auto_scrape_status = 'needs_review'
         ORDER BY COALESCE(s.last_scraped_at, s.updated_at) DESC, s.id DESC
         LIMIT ?",
    )
    .bind(i64::try_from(limit.clamp(1, 200)).unwrap_or(50))
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let review_raw: Option<String> = row
            .try_get("auto_scrape_review_json")
            .map_err(|err| MeloError::Message(err.to_string()))?;
        let candidate = review_raw
            .as_deref()
            .and_then(|raw| serde_json::from_str::<AutoScrapeReviewCandidate>(raw).ok());
        items.push(AutoScrapeReviewItem {
            song_id: row
                .try_get("id")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            title: row
                .try_get("title")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            artist: row
                .try_get("artist")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            album: row
                .try_get("album")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            duration_seconds: row
                .try_get("duration_seconds")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            auto_scrape_status: row
                .try_get("auto_scrape_status")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            is_instrumental: row
                .try_get::<i64, _>("is_instrumental")
                .map_err(|err| MeloError::Message(err.to_string()))?
                != 0,
            last_scraped_at: row
                .try_get("last_scraped_at")
                .map_err(|err| MeloError::Message(err.to_string()))?,
            candidate,
        });
    }

    Ok(AutoScrapeReviewListResponse {
        total: u64::try_from(total).unwrap_or(0),
        items,
    })
}

/// 更新单曲自动刮削状态（标记纯音乐、忽略并锁定、解锁或立即高优重刮）。
///
/// # 参数
/// - `state`：应用状态
/// - `song_id`：歌曲 ID
/// - `action`：状态动作
///
/// # 返回值
/// - `MeloResult<UpdateSongScrapeStateResponse>`：更新后的状态摘要
pub async fn update_song_scrape_state(
    state: &AppState,
    song_id: i64,
    action: SongScrapeAction,
) -> MeloResult<UpdateSongScrapeStateResponse> {
    let pool = connect(state.library.settings()).await?;
    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM songs WHERE id = ? LIMIT 1")
        .bind(song_id)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if exists.is_none() {
        return Err(MeloError::SongNotFound(song_id));
    }

    let mut enqueued_job_id = None;
    match action {
        SongScrapeAction::MarkInstrumental => {
            sqlx::query(
                "UPDATE songs
                 SET is_instrumental = 1,
                     auto_scrape_status = 'instrumental',
                     auto_scrape_review_json = NULL
                 WHERE id = ?",
            )
            .bind(song_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }
        SongScrapeAction::UnmarkInstrumental => {
            sqlx::query(
                "UPDATE songs
                 SET is_instrumental = 0,
                     auto_scrape_status = CASE WHEN scrape_locked = 1 THEN 'locked' ELSE 'none' END
                 WHERE id = ?",
            )
            .bind(song_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }
        SongScrapeAction::DismissReview => {
            mark_song_manually_locked(state.library.settings(), song_id).await?;
        }
        SongScrapeAction::Unlock => {
            sqlx::query(
                "UPDATE songs
                 SET scrape_locked = 0,
                     auto_scrape_status = 'none',
                     last_scraped_at = NULL
                 WHERE id = ?",
            )
            .bind(song_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        }
        SongScrapeAction::RetryNow => {
            sqlx::query(
                "UPDATE songs
                 SET scrape_locked = 0,
                     auto_scrape_status = 'pending',
                     last_scraped_at = NULL,
                     auto_scrape_review_json = NULL
                 WHERE id = ?",
            )
            .bind(song_id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;

            let payload = AutoScrapeJobPayload {
                song_id,
                trigger: "retry_now".to_string(),
                force_unlocked: true,
            };
            let outcome = state
                .jobloom
                .enqueue(JOB_AUTO_SCRAPE_SONG, payload)
                .map_err(|err| MeloError::Message(err.to_string()))?
                .queue(AUTO_SCRAPE_QUEUE)
                .dedup_key(song_dedup_key(song_id))
                .priority(Priority::HIGH)
                .send()
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
            enqueued_job_id = Some(outcome.job.id);
        }
    }

    let row = sqlx::query(
        "SELECT auto_scrape_status, scrape_locked, is_instrumental FROM songs WHERE id = ?",
    )
    .bind(song_id)
    .fetch_one(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(UpdateSongScrapeStateResponse {
        song_id,
        auto_scrape_status: row
            .try_get("auto_scrape_status")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        scrape_locked: row
            .try_get::<i64, _>("scrape_locked")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        is_instrumental: row
            .try_get::<i64, _>("is_instrumental")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        enqueued_job_id,
    })
}

/// 单曲自动刮削实际执行流程（供 JobLoom `auto_scrape_song` Worker 调用）。
async fn execute_auto_scrape_song(
    library: &LibraryService,
    plugins: &PluginRegistry,
    payload: &AutoScrapeJobPayload,
) -> MeloResult<serde_json::Value> {
    let settings = library.settings();
    let Some(snap) = load_song_scrape_snapshot(settings, payload.song_id).await? else {
        return Ok(serde_json::json!({ "outcome": "song_not_found", "song_id": payload.song_id }));
    };

    if snap.scrape_locked && !payload.force_unlocked {
        return Ok(serde_json::json!({ "outcome": "skipped_locked", "song_id": snap.song_id }));
    }

    // L1 纯音乐启发式提前识别：若命中则落标，后续跳过歌词补全。
    let mut is_instrumental = snap.is_instrumental
        || scrape::is_instrumental_by_heuristic(&snap.title, snap.genre.as_deref());
    if is_instrumental && !snap.is_instrumental {
        set_song_instrumental(settings, snap.song_id).await?;
    }

    let still_needs_cover_or_tags = !snap.has_cover
        || snap
            .artist
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
        || snap
            .album
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
        || snap
            .genre
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
        || snap.year.is_none_or(|y| y <= 0);
    let still_needs_lyrics = !snap.has_lyrics && !is_instrumental;

    if !still_needs_cover_or_tags && !still_needs_lyrics {
        let status = if is_instrumental {
            "instrumental"
        } else {
            "applied"
        };
        record_scrape_outcome(settings, snap.song_id, status, None).await?;
        return Ok(serde_json::json!({ "outcome": status, "song_id": snap.song_id }));
    }

    let search_req = ScrapeSearchRequest {
        title: snap.title.clone(),
        artist: snap.artist.clone(),
        album: snap.album.clone(),
        duration_seconds: snap.duration_seconds,
        file_name_hint: Path::new(&snap.path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_string),
        plugin_ids: None,
    };

    let search_resp = scrape::scrape_search(plugins, &search_req)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    let Some(best) = search_resp.candidates.into_iter().next() else {
        record_scrape_outcome(settings, snap.song_id, "no_match", None).await?;
        return Ok(serde_json::json!({ "outcome": "no_match", "song_id": snap.song_id }));
    };

    match scrape::evaluate_auto_scrape_decision(&search_req, &best) {
        AutoScrapeVerdict::NoMatch { reason } => {
            record_scrape_outcome(settings, snap.song_id, "no_match", None).await?;
            Ok(serde_json::json!({
                "outcome": "no_match",
                "reason": reason,
                "song_id": snap.song_id,
            }))
        }
        AutoScrapeVerdict::NeedsReview { reason } => {
            let review_candidate = build_review_candidate(&best, reason.clone());
            let review_json = serde_json::to_string(&review_candidate).ok();
            record_scrape_outcome(
                settings,
                snap.song_id,
                "needs_review",
                review_json.as_deref(),
            )
            .await?;
            Ok(serde_json::json!({
                "outcome": "needs_review",
                "reason": reason,
                "match_score": best.match_score,
                "song_id": snap.song_id,
            }))
        }
        AutoScrapeVerdict::AutoApply => {
            let mut lyrics_text = best.candidate.lyrics_lrc.clone();
            let mut lyrics_format: Option<String> = None;
            let mut cover_data_url = None;
            let mut cover_mime = None;

            if (!snap.has_cover || still_needs_lyrics)
                && let Ok(resolved) = scrape::scrape_resolve(
                    plugins,
                    &ScrapeResolveRequest {
                        plugin_id: best.plugin_id.clone(),
                        external_id: best.candidate.external_id.clone(),
                        title: best
                            .candidate
                            .title
                            .clone()
                            .unwrap_or_else(|| snap.title.clone()),
                        artist: best
                            .candidate
                            .artist
                            .clone()
                            .or_else(|| snap.artist.clone()),
                        album: best.candidate.album.clone().or_else(|| snap.album.clone()),
                        duration_seconds: best.candidate.duration_seconds.or(snap.duration_seconds),
                        cover_url: best.candidate.cover_url.clone(),
                        fetch_cover: Some(!snap.has_cover),
                        lyrics_plugin_id: None,
                        prefer_verbatim: Some(true),
                    },
                )
                .await
            {
                if resolved
                    .lyrics_candidates
                    .iter()
                    .any(|c| c.instrumental == Some(true))
                {
                    is_instrumental = true;
                    set_song_instrumental(settings, snap.song_id).await?;
                }
                if !is_instrumental
                    && still_needs_lyrics
                    && let Some(first) = resolved.lyrics_candidates.into_iter().next()
                {
                    let (picked_text, picked_fmt) = if let Some(v) = first
                        .verbatim_lyrics
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        (Some(v.to_string()), first.format.clone())
                    } else if let Some(s) = first
                        .synced_lyrics
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        (Some(s.to_string()), Some("lrc".to_string()))
                    } else {
                        (
                            first
                                .plain_lyrics
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string),
                            Some("plain".to_string()),
                        )
                    };
                    if picked_text.is_some() {
                        lyrics_text = picked_text;
                        lyrics_format = picked_fmt;
                    }
                }
                if resolved.cover_preview_data_url.is_some() {
                    cover_data_url = resolved.cover_preview_data_url;
                    cover_mime = resolved.cover_mime;
                }
            }

            let apply_req = ScrapeApplyRequest {
                song_id: snap.song_id,
                mode: ScrapeApplyMode::OnlyEmpty,
                fields: ScrapeApplyFields {
                    title: None, // 自动刮削绝不篡改已有标题
                    artist: best.candidate.artist.clone(),
                    album: best.candidate.album.clone(),
                    album_artist: best.candidate.album_artist.clone(),
                    year: best.candidate.year.and_then(|y| i32::try_from(y).ok()),
                    genre: best.candidate.genre.clone(),
                    track_number: best.candidate.track_number,
                    disc_number: best.candidate.disc_number,
                    bpm: best.candidate.bpm,
                    language: best.candidate.language.clone(),
                    grouping: best.candidate.grouping.clone(),
                    comment: best.candidate.comment.clone(),
                    composer: best.candidate.composer.clone(),
                    lyricist: best.candidate.lyricist.clone(),
                    arranger: best.candidate.arranger.clone(),
                },
                apply_cover: !snap.has_cover
                    && (cover_data_url.is_some() || best.candidate.cover_url.is_some()),
                cover_plugin_id: Some(best.plugin_id.clone()),
                cover_url: best.candidate.cover_url.clone(),
                cover_data_url,
                cover_mime,
                apply_lyrics: !is_instrumental && still_needs_lyrics && lyrics_text.is_some(),
                lyrics_text,
                lyrics_format,
                allow_overlay_fallback: Some(true),
                ..Default::default()
            };

            let applied = scrape::scrape_apply(library, plugins, &apply_req).await?;
            let final_status = if is_instrumental && applied.applied_fields.is_empty() {
                "instrumental"
            } else {
                "applied"
            };
            record_scrape_outcome(settings, snap.song_id, final_status, None).await?;
            Ok(serde_json::json!({
                "outcome": final_status,
                "song_id": snap.song_id,
                "applied_fields": applied.applied_fields,
                "match_score": best.match_score,
            }))
        }
    }
}

fn build_review_candidate(item: &ScrapeMetadataItem, reason: String) -> AutoScrapeReviewCandidate {
    AutoScrapeReviewCandidate {
        plugin_id: item.plugin_id.clone(),
        plugin_name: item.plugin_name.clone(),
        match_score: item.match_score,
        reason,
        external_id: item.candidate.external_id.clone(),
        title: item.candidate.title.clone(),
        artist: item.candidate.artist.clone(),
        album: item.candidate.album.clone(),
        year: item.candidate.year.and_then(|y| i32::try_from(y).ok()),
        genre: item.candidate.genre.clone(),
        cover_url: item.candidate.cover_url.clone(),
    }
}

fn matches_any_auto_scrape_root(
    snap: &SongScrapeSnapshot,
    enabled_roots: &[crate::domain::library::repository::LibraryRootRecord],
) -> bool {
    let song_norm = LibraryRepository::normalize_root_path(&snap.path);
    enabled_roots.iter().any(|root| {
        let root_norm = LibraryRepository::normalize_root_path(&root.path);
        let under_root = song_norm == root_norm
            || song_norm
                .strip_prefix(&root_norm)
                .is_some_and(|rest| rest.starts_with('/'));
        if !under_root {
            return false;
        }
        if let Some(imported_after) = root.auto_scrape_imported_after.as_deref()
            && snap.created_at.as_str() < imported_after
        {
            return false;
        }
        true
    })
}

async fn load_song_scrape_snapshot(
    settings: &Settings,
    song_id: i64,
) -> MeloResult<Option<SongScrapeSnapshot>> {
    let pool = connect(settings).await?;
    let row = sqlx::query(
        "SELECT s.id, s.path, s.title, a.name AS artist, al.title AS album,
                s.genre, s.year, s.duration_seconds, s.added_at,
                s.scrape_locked, s.is_instrumental, s.auto_scrape_status, s.last_scraped_at,
                CASE WHEN EXISTS (
                    SELECT 1 FROM artwork_refs ar
                    WHERE (ar.owner_kind = 'song' AND ar.owner_id = s.id)
                       OR (s.album_id IS NOT NULL AND ar.owner_kind = 'album' AND ar.owner_id = s.album_id)
                ) THEN 1 ELSE 0 END AS has_cover,
                CASE WHEN s.lyrics IS NOT NULL AND TRIM(s.lyrics) != '' THEN 1 ELSE 0 END AS has_lyrics
         FROM songs s
         LEFT JOIN artists a ON a.id = s.artist_id
         LEFT JOIN albums al ON al.id = s.album_id
         WHERE s.id = ?
         LIMIT 1",
    )
    .bind(song_id)
    .fetch_optional(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    row.as_ref().map(hydrate_song_scrape_snapshot).transpose()
}

fn hydrate_song_scrape_snapshot(row: &sqlx::sqlite::SqliteRow) -> MeloResult<SongScrapeSnapshot> {
    Ok(SongScrapeSnapshot {
        song_id: row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        path: row
            .try_get("path")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        title: row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        artist: row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        album: row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        genre: row
            .try_get("genre")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        year: row
            .try_get("year")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        duration_seconds: row
            .try_get("duration_seconds")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        has_cover: row
            .try_get::<i64, _>("has_cover")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        has_lyrics: row
            .try_get::<i64, _>("has_lyrics")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        scrape_locked: row
            .try_get::<i64, _>("scrape_locked")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        is_instrumental: row
            .try_get::<i64, _>("is_instrumental")
            .map_err(|err| MeloError::Message(err.to_string()))?
            != 0,
        auto_scrape_status: row
            .try_get("auto_scrape_status")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        last_scraped_at: row
            .try_get("last_scraped_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        created_at: row
            .try_get("added_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
    })
}

async fn set_song_instrumental(settings: &Settings, song_id: i64) -> MeloResult<()> {
    let pool = connect(settings).await?;
    sqlx::query("UPDATE songs SET is_instrumental = 1 WHERE id = ?")
        .bind(song_id)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

async fn record_scrape_outcome(
    settings: &Settings,
    song_id: i64,
    status: &str,
    review_json: Option<&str>,
) -> MeloResult<()> {
    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    sqlx::query(
        "UPDATE songs
         SET auto_scrape_status = ?,
             auto_scrape_review_json = ?,
             last_scraped_at = ?,
             scrape_attempts = scrape_attempts + 1
         WHERE id = ?",
    )
    .bind(status)
    .bind(review_json)
    .bind(&now)
    .bind(song_id)
    .execute(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}
