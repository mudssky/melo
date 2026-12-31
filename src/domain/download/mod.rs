//! YouTube / Bilibili 视频与音乐下载入库引擎（基于 JobLoom 持久化任务队列 + 外部 `yt-dlp` / `ffmpeg`）。

pub mod subtitles;
pub mod ytdlp;

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use jobloom::{
    ExecutionResult, JobOptions, Priority, RateLimitPolicy, RetryPolicy, SubmitRunItem,
    SubmitRunRequest,
};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use utoipa::ToSchema;
use uuid::Uuid;

pub use subtitles::{
    DanmakuItem, SongDanmakuResponse, find_song_danmaku_path, find_song_mv_path,
    parse_bilibili_danmaku_xml, subtitle_to_lrc,
};
pub use ytdlp::{
    DownloadExecutionSpec, DownloadProbeEntry, DownloadProbeResponse, DownloadSubtitleTrack,
    DownloaderStatusResponse, MediaDownloadMode, build_downloader_status, probe_media_url,
    sanitize_file_stem, validate_download_url,
};

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::error::{MeloError, MeloResult};
use crate::daemon::app::AppState;
use crate::domain::library::repository::LibraryRootRecord;
use crate::domain::library::scanner::{ScanMode, ScanOptions};
use crate::domain::library::tag_writer::{EmbeddedTagPatch, write_embedded_tags_atomic};
use crate::domain::library::tags::set_song_custom_fields;
use crate::domain::tools::{default_download_dir, resolve_ffmpeg_bin, resolve_ytdlp_bin};

/// JobLoom 媒体下载专用队列名（与自动刮削、默认队列隔离，配合 `fair_queues` 防止互相阻塞）。
pub const MEDIA_DOWNLOAD_QUEUE: &str = "media_download";

/// JobLoom 单条媒体下载任务类型名。
pub const JOB_MEDIA_DOWNLOAD_ITEM: &str = "media_download_item";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DownloadJobPayload {
    task_id: String,
}

/// 前端提交的单条下载条目覆盖信息（支持单视频或分 P/合集批量提交）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SubmitDownloadEntryInput {
    /// 目标视频 URL。
    pub url: String,
    /// 可选平台视频 ID。
    #[serde(default)]
    pub source_id: Option<String>,
    /// 曲目标题。
    pub title: String,
    /// 可选艺人（默认使用 UP 主名，搬运场景可手动改为原唱）。
    #[serde(default)]
    pub artist: Option<String>,
    /// 可选专辑/合集名。
    #[serde(default)]
    pub album: Option<String>,
    /// 可选原始 UP 主/频道名（记入自定义字段 `uploader`）。
    #[serde(default)]
    pub uploader: Option<String>,
    /// 可选缩略图 URL（仅用于任务卡片展示）。
    #[serde(default)]
    pub cover_url: Option<String>,
}

/// 提交下载任务请求体。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SubmitDownloadRequest {
    /// 来源平台（`bilibili` / `youtube` / `web`）。
    pub source_platform: String,
    /// 下载形态：`audio_only`（纯最高音质原轨）或 `audio_with_mv`（原轨 + 伴随 MV 视频）。
    #[serde(default)]
    pub mode: MediaDownloadMode,
    /// 落盘目标的已注册 `library_roots` ID（留空或 0 时自动使用独立隔离的 `{data_dir}/downloads`「下载收歌」曲库根）。
    #[serde(default)]
    pub root_id: Option<i64>,
    /// 可选目标根目录下的相对子目录（例如 `OST/Anime`，禁止 `..` 穿越）。
    #[serde(default)]
    pub sub_dir: Option<String>,
    /// 可选截取视频第 N 秒静帧作为封面（留空则使用视频原缩略图）。
    #[serde(default)]
    pub cover_frame_seconds: Option<f64>,
    /// 可选将指定语言字幕转为 `.lrc` 歌词。
    #[serde(default)]
    pub subtitle_lang: Option<String>,
    /// 是否为 B 站视频保存 `.danmaku.xml` 弹幕 sidecar（默认 true）。
    #[serde(default = "default_true")]
    pub save_danmaku: bool,
    /// 入库后是否置 `scrape_locked = 1` 防止自动刮削覆盖封面/艺人（默认 true）。
    #[serde(default = "default_true")]
    pub lock_auto_scrape: bool,
    /// 附加自定义字段（如 `series=OST`）。
    #[serde(default)]
    pub custom_fields: BTreeMap<String, String>,
    /// 待下载条目列表（单视频 1 条；分 P/合集可多条，自动建 JobLoom Batch Run）。
    pub entries: Vec<SubmitDownloadEntryInput>,
}

fn default_true() -> bool {
    true
}

/// 持久化媒体下载任务记录（供下载中心实时轮询展示）。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MediaDownloadTaskRecord {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jobloom_job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jobloom_run_id: Option<String>,
    pub url: String,
    pub source_platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    pub mode: MediaDownloadMode,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploader: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    pub target_dir: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    pub progress_percent: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_audio_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_mv_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_danmaku_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_lyrics_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// 提交下载任务响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SubmitDownloadResponse {
    /// 若提交多条（分 P/合集），返回对应的 JobLoom Batch Run ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// 本次创建的下载任务记录列表。
    pub tasks: Vec<MediaDownloadTaskRecord>,
}

/// 下载任务列表响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MediaDownloadTaskListResponse {
    pub items: Vec<MediaDownloadTaskRecord>,
}

/// 在 `AppState.jobloom` 上注册 `media_download_item` 消费处理器。
pub fn register_media_download_job(state: &AppState) -> MeloResult<()> {
    let state_for_job = state.clone();
    let options = JobOptions {
        retry: RetryPolicy {
            max_attempts: 2,
            ..Default::default()
        },
        rate_limit: Some(RateLimitPolicy {
            resource: "media_download_ytdlp".to_string(),
            max_concurrency: Some(1),
            min_start_interval_ms: Some(1_000),
        }),
        ..Default::default()
    };

    match state.jobloom.register_job_with_options(
        JOB_MEDIA_DOWNLOAD_ITEM,
        options,
        move |ctx, job| {
            let state = state_for_job.clone();
            async move {
                let payload: DownloadJobPayload = match job.payload() {
                    Ok(p) => p,
                    Err(err) => return ExecutionResult::failed(format!("invalid_payload: {err}")),
                };
                match execute_download_task(&state, &payload.task_id, &ctx).await {
                    Ok(summary) => ExecutionResult::completed(Some(summary)),
                    Err(err) => {
                        let msg = err.to_string();
                        let _ = mark_task_failed(state.library.settings(), &payload.task_id, &msg)
                            .await;
                        ExecutionResult::failed(msg)
                    }
                }
            }
        },
    ) {
        Ok(()) | Err(jobloom::JobLoomError::AlreadyExists(_)) => Ok(()),
        Err(err) => Err(MeloError::Message(format!(
            "jobloom_register_media_download_failed: {err}"
        ))),
    }
}

/// 确保默认独立下载目录 `{data_dir}/downloads` 存在并登记为可写曲库根「下载收歌」，
/// 与用户既有曲库目录物理隔离，同时自动支持曲库扫描、搜索与播放。
pub async fn ensure_default_download_root(state: &AppState) -> MeloResult<LibraryRootRecord> {
    let dir = default_download_dir(state.library.settings());
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| MeloError::Message(format!("default_download_dir_create_failed: {err}")))?;
    let path_str = dir.to_string_lossy().into_owned();
    let repo = state.library.repository();
    let pool = connect(state.library.settings()).await?;
    if let Some(existing_id) = repo.find_library_root_id_by_path(&pool, &path_str).await?
        && let Some(record) = repo.get_library_root(existing_id).await?
    {
        return Ok(record);
    }
    repo.upsert_library_root(&path_str, Some("下载收歌"), false, true, false)
        .await
}

/// 解析目标落盘目录（强制约束在已注册的 `library_roots` 子树内，禁止路径穿越；
/// 当 `root_id` 为空或 `<= 0` 时自动落到独立隔离的 `{data_dir}/downloads` 曲库根）。
pub async fn resolve_safe_target_dir(
    state: &AppState,
    root_id: Option<i64>,
    sub_dir: Option<&str>,
) -> MeloResult<PathBuf> {
    let root = match root_id.filter(|id| *id > 0) {
        Some(id) => state
            .library
            .repository()
            .get_library_root(id)
            .await?
            .ok_or_else(|| MeloError::Message(format!("library_root_not_found:{id}")))?,
        None => ensure_default_download_root(state).await?,
    };
    if root.read_only {
        return Err(MeloError::Message("library_root_is_read_only".to_string()));
    }
    let mut target = PathBuf::from(&root.path);
    if let Some(sub) = sub_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let rel = Path::new(sub);
        if rel.is_absolute()
            || rel.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(MeloError::Message("invalid_download_sub_dir".to_string()));
        }
        target = target.join(rel);
    }
    Ok(target)
}

/// 提交单曲或分 P/合集下载任务至 SQLite 与 JobLoom `media_download` 队列。
pub async fn submit_download_request(
    state: &AppState,
    req: &SubmitDownloadRequest,
) -> MeloResult<SubmitDownloadResponse> {
    if req.entries.is_empty() {
        return Err(MeloError::Message("download_entries_empty".to_string()));
    }
    if req.entries.len() > 100 {
        return Err(MeloError::Message(
            "download_entries_exceed_limit_100".to_string(),
        ));
    }

    let target_dir = resolve_safe_target_dir(state, req.root_id, req.sub_dir.as_deref()).await?;
    let pool = connect(state.library.settings()).await?;
    let now = crate::core::db::now_text();
    let proxy_url = state.settings.plugins.proxy_url.clone();

    let mut tasks = Vec::with_capacity(req.entries.len());
    for entry in &req.entries {
        let valid_url = validate_download_url(&entry.url)?;
        let title = entry.title.trim();
        if title.is_empty() {
            return Err(MeloError::Message("download_title_empty".to_string()));
        }
        let id = Uuid::new_v4().to_string();
        let artist = entry
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| entry.uploader.clone());
        let spec = DownloadExecutionSpec {
            url: valid_url.clone(),
            source_platform: req.source_platform.trim().to_ascii_lowercase(),
            source_id: entry.source_id.clone(),
            mode: req.mode,
            title: title.to_string(),
            artist: artist.clone(),
            album: entry
                .album
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            uploader: entry.uploader.clone(),
            target_dir: target_dir.clone(),
            cover_frame_seconds: req.cover_frame_seconds,
            subtitle_lang: req
                .subtitle_lang
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            save_danmaku: req.save_danmaku,
            lock_auto_scrape: req.lock_auto_scrape,
            custom_fields: req.custom_fields.clone(),
            proxy_url: proxy_url.clone(),
        };
        let options_json =
            serde_json::to_string(&spec).map_err(|err| MeloError::Message(err.to_string()))?;

        sqlx::query(
            "INSERT INTO media_download_tasks (
                id, url, source_platform, source_id, mode, title, artist, album, uploader,
                cover_url, target_dir, status, phase, progress_percent, options_json,
                created_at, updated_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'queued', 'queued', 0, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&spec.url)
        .bind(&spec.source_platform)
        .bind(&spec.source_id)
        .bind(spec.mode.as_str())
        .bind(&spec.title)
        .bind(&spec.artist)
        .bind(&spec.album)
        .bind(&spec.uploader)
        .bind(&entry.cover_url)
        .bind(target_dir.to_string_lossy().as_ref())
        .bind(&options_json)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

        tasks.push(MediaDownloadTaskRecord {
            id,
            jobloom_job_id: None,
            jobloom_run_id: None,
            url: spec.url,
            source_platform: spec.source_platform,
            source_id: spec.source_id,
            mode: spec.mode,
            title: spec.title,
            artist: spec.artist,
            album: spec.album,
            uploader: spec.uploader,
            cover_url: entry.cover_url.clone(),
            target_dir: target_dir.to_string_lossy().into_owned(),
            status: "queued".to_string(),
            phase: Some("queued".to_string()),
            progress_percent: 0,
            output_audio_path: None,
            output_mv_path: None,
            output_danmaku_path: None,
            output_lyrics_path: None,
            song_id: None,
            error_message: None,
            created_at: now.clone(),
            updated_at: now.clone(),
        });
    }

    let mut run_id = None;
    if tasks.len() == 1 {
        let task = &mut tasks[0];
        let outcome = state
            .jobloom
            .enqueue(
                JOB_MEDIA_DOWNLOAD_ITEM,
                DownloadJobPayload {
                    task_id: task.id.clone(),
                },
            )
            .map_err(|err| MeloError::Message(err.to_string()))?
            .queue(MEDIA_DOWNLOAD_QUEUE)
            .priority(Priority::HIGH)
            .send()
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        task.jobloom_job_id = Some(outcome.job.id.clone());
        sqlx::query("UPDATE media_download_tasks SET jobloom_job_id = ? WHERE id = ?")
            .bind(&outcome.job.id)
            .bind(&task.id)
            .execute(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
    } else {
        let items: Vec<SubmitRunItem> = tasks
            .iter()
            .map(|t| {
                let mut item = SubmitRunItem::new(serde_json::json!({ "task_id": t.id }));
                item.item_key = Some(t.id.clone());
                item.priority = Some(Priority::NORMAL);
                item
            })
            .collect();
        let mut run_req = SubmitRunRequest::new(JOB_MEDIA_DOWNLOAD_ITEM, items);
        run_req.queue = MEDIA_DOWNLOAD_QUEUE.to_string();
        run_req.run_concurrency = 1;
        run_req.metadata_json = Some(serde_json::json!({
            "source_platform": req.source_platform,
            "mode": req.mode.as_str(),
            "count": tasks.len(),
        }));
        let run = state
            .jobloom
            .submit_run(run_req)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
        run_id = Some(run.id.clone());
        for task in &mut tasks {
            task.jobloom_run_id = Some(run.id.clone());
            sqlx::query("UPDATE media_download_tasks SET jobloom_run_id = ? WHERE id = ?")
                .bind(&run.id)
                .bind(&task.id)
                .execute(&pool)
                .await
                .map_err(|err| MeloError::Message(err.to_string()))?;
        }
    }

    Ok(SubmitDownloadResponse { run_id, tasks })
}

/// 查询最近的下载任务列表。
pub async fn list_download_tasks(
    settings: &Settings,
    limit: usize,
) -> MeloResult<MediaDownloadTaskListResponse> {
    let pool = connect(settings).await?;
    let rows = sqlx::query(
        "SELECT id, jobloom_job_id, jobloom_run_id, url, source_platform, source_id, mode,
                title, artist, album, uploader, cover_url, target_dir, status, phase,
                progress_percent, output_audio_path, output_mv_path, output_danmaku_path,
                output_lyrics_path, song_id, error_message, created_at, updated_at
         FROM media_download_tasks
         ORDER BY created_at DESC, id DESC
         LIMIT ?",
    )
    .bind(i64::try_from(limit.clamp(1, 200)).unwrap_or(50))
    .fetch_all(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(hydrate_download_task(&row)?);
    }
    Ok(MediaDownloadTaskListResponse { items })
}

/// 重试一条失败的下载任务（重新入队至 JobLoom `media_download`）。
pub async fn retry_download_task(
    state: &AppState,
    task_id: &str,
) -> MeloResult<MediaDownloadTaskRecord> {
    let pool = connect(state.library.settings()).await?;
    let exists: Option<String> =
        sqlx::query_scalar("SELECT id FROM media_download_tasks WHERE id = ? LIMIT 1")
            .bind(task_id)
            .fetch_optional(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?;
    if exists.is_none() {
        return Err(MeloError::Message(format!(
            "download_task_not_found:{task_id}"
        )));
    }

    let now = crate::core::db::now_text();
    let outcome = state
        .jobloom
        .enqueue(
            JOB_MEDIA_DOWNLOAD_ITEM,
            DownloadJobPayload {
                task_id: task_id.to_string(),
            },
        )
        .map_err(|err| MeloError::Message(err.to_string()))?
        .queue(MEDIA_DOWNLOAD_QUEUE)
        .priority(Priority::HIGH)
        .send()
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    sqlx::query(
        "UPDATE media_download_tasks
         SET status = 'queued', phase = 'queued', progress_percent = 0,
             error_message = NULL, jobloom_job_id = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(&outcome.job.id)
    .bind(&now)
    .bind(task_id)
    .execute(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    let row = sqlx::query(
        "SELECT id, jobloom_job_id, jobloom_run_id, url, source_platform, source_id, mode,
                title, artist, album, uploader, cover_url, target_dir, status, phase,
                progress_percent, output_audio_path, output_mv_path, output_danmaku_path,
                output_lyrics_path, song_id, error_message, created_at, updated_at
         FROM media_download_tasks WHERE id = ? LIMIT 1",
    )
    .bind(task_id)
    .fetch_one(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    hydrate_download_task(&row)
}

async fn execute_download_task(
    state: &AppState,
    task_id: &str,
    ctx: &jobloom::JobContext,
) -> MeloResult<serde_json::Value> {
    let settings = state.library.settings();
    let pool = connect(settings).await?;
    let options_json: String =
        sqlx::query_scalar("SELECT options_json FROM media_download_tasks WHERE id = ? LIMIT 1")
            .bind(task_id)
            .fetch_optional(&pool)
            .await
            .map_err(|err| MeloError::Message(err.to_string()))?
            .ok_or_else(|| MeloError::Message(format!("download_task_not_found:{task_id}")))?;
    let spec: DownloadExecutionSpec = serde_json::from_str(&options_json)
        .map_err(|err| MeloError::Message(format!("invalid_download_spec: {err}")))?;

    update_task_progress(settings, task_id, "running", "starting", 5).await?;
    let _ = ctx.report_phase("starting").await;

    let settings_for_cb = settings.clone();
    let task_id_owned = task_id.to_string();
    let (ytdlp_bin, _) = resolve_ytdlp_bin(settings);
    let (ffmpeg_bin, _) = resolve_ffmpeg_bin(settings);
    let outputs =
        ytdlp::run_ytdlp_download(&spec, task_id, &ytdlp_bin, &ffmpeg_bin, |phase, pct| {
            let s = settings_for_cb.clone();
            let tid = task_id_owned.clone();
            tokio::spawn(async move {
                let _ = update_task_progress(&s, &tid, "running", phase, i64::from(pct)).await;
            });
        })
        .await?;

    update_task_progress(settings, task_id, "running", "indexing", 95).await?;
    let _ = ctx.report_phase("indexing").await;

    // 写入基础标准音频标签（标题 / 艺人 / 专辑），失败不阻断入库
    let patch = EmbeddedTagPatch {
        title: Some(spec.title.clone()),
        artist: spec.artist.clone(),
        album: spec.album.clone(),
        ..Default::default()
    };
    let _ = write_embedded_tags_atomic(&outputs.audio_path, &patch, false);

    // 触发目录增量扫描以索引新落盘曲目（含 sidecar 封面与 LRC 歌词）
    let _ = state
        .scan_manager
        .run_scan_and_wait(
            state.library.clone(),
            Some(state.runtime_tasks_store()),
            vec![spec.target_dir.clone()],
            ScanOptions {
                mode: ScanMode::Incremental,
                prune_missing: false,
                concurrency: 2,
            },
        )
        .await;

    let audio_path_str = outputs.audio_path.to_string_lossy().into_owned();
    let song_id: Option<i64> = sqlx::query_scalar("SELECT id FROM songs WHERE path = ? LIMIT 1")
        .bind(&audio_path_str)
        .fetch_optional(&pool)
        .await
        .map_err(|err| MeloError::Message(err.to_string()))?;

    if let Some(sid) = song_id {
        let mut fields = spec.custom_fields.clone();
        fields.insert("source_platform".to_string(), spec.source_platform.clone());
        fields.insert("source_url".to_string(), spec.url.clone());
        if let Some(ref src_id) = spec.source_id {
            fields.insert("source_id".to_string(), src_id.clone());
        }
        if let Some(ref uploader) = spec.uploader {
            fields.insert("uploader".to_string(), uploader.clone());
        }
        let _ = set_song_custom_fields(settings, sid, &fields).await;
        if spec.lock_auto_scrape {
            let _ = crate::daemon::auto_scrape::mark_song_manually_locked(settings, sid).await;
        }
    }

    let now = crate::core::db::now_text();
    sqlx::query(
        "UPDATE media_download_tasks
         SET status = 'completed',
             phase = 'completed',
             progress_percent = 100,
             output_audio_path = ?,
             output_mv_path = ?,
             output_danmaku_path = ?,
             output_lyrics_path = ?,
             song_id = ?,
             error_message = NULL,
             updated_at = ?
         WHERE id = ?",
    )
    .bind(&audio_path_str)
    .bind(
        outputs
            .mv_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    )
    .bind(
        outputs
            .danmaku_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    )
    .bind(
        outputs
            .lyrics_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    )
    .bind(song_id)
    .bind(&now)
    .bind(task_id)
    .execute(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;

    Ok(serde_json::json!({
        "task_id": task_id,
        "song_id": song_id,
        "audio_path": audio_path_str,
        "has_mv": outputs.mv_path.is_some(),
        "has_danmaku": outputs.danmaku_path.is_some(),
        "has_lyrics": outputs.lyrics_path.is_some(),
    }))
}

async fn update_task_progress(
    settings: &Settings,
    task_id: &str,
    status: &str,
    phase: &str,
    progress_percent: i64,
) -> MeloResult<()> {
    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    sqlx::query(
        "UPDATE media_download_tasks
         SET status = ?, phase = ?, progress_percent = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(status)
    .bind(phase)
    .bind(progress_percent)
    .bind(&now)
    .bind(task_id)
    .execute(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

async fn mark_task_failed(settings: &Settings, task_id: &str, error: &str) -> MeloResult<()> {
    let pool = connect(settings).await?;
    let now = crate::core::db::now_text();
    sqlx::query(
        "UPDATE media_download_tasks
         SET status = 'failed', phase = 'failed', error_message = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(error)
    .bind(&now)
    .bind(task_id)
    .execute(&pool)
    .await
    .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(())
}

fn hydrate_download_task(row: &sqlx::sqlite::SqliteRow) -> MeloResult<MediaDownloadTaskRecord> {
    let mode_raw: String = row
        .try_get("mode")
        .map_err(|err| MeloError::Message(err.to_string()))?;
    Ok(MediaDownloadTaskRecord {
        id: row
            .try_get("id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        jobloom_job_id: row
            .try_get("jobloom_job_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        jobloom_run_id: row
            .try_get("jobloom_run_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        url: row
            .try_get("url")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        source_platform: row
            .try_get("source_platform")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        source_id: row
            .try_get("source_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        mode: MediaDownloadMode::from_db(&mode_raw),
        title: row
            .try_get("title")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        artist: row
            .try_get("artist")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        album: row
            .try_get("album")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        uploader: row
            .try_get("uploader")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        cover_url: row
            .try_get("cover_url")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        target_dir: row
            .try_get("target_dir")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        status: row
            .try_get("status")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        phase: row
            .try_get("phase")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        progress_percent: row
            .try_get("progress_percent")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        output_audio_path: row
            .try_get("output_audio_path")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        output_mv_path: row
            .try_get("output_mv_path")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        output_danmaku_path: row
            .try_get("output_danmaku_path")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        output_lyrics_path: row
            .try_get("output_lyrics_path")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        song_id: row
            .try_get("song_id")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        error_message: row
            .try_get("error_message")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        created_at: row
            .try_get("created_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
        updated_at: row
            .try_get("updated_at")
            .map_err(|err| MeloError::Message(err.to_string()))?,
    })
}
