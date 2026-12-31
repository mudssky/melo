//! 基于外部 `yt-dlp` 与 `ffmpeg` 的视频/音乐预解析与最高音质原轨/MV 下载执行器。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::time::timeout;
use utoipa::ToSchema;

use super::subtitles::subtitle_to_lrc;
use crate::core::error::{MeloError, MeloResult};
use crate::domain::tools::{SystemToolsResponse, ToolSource};

/// 下载形态：纯最高音质原轨（一图流）或原轨 + 伴随 MV 视频。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaDownloadMode {
    /// 仅下载最高音质原轨（零二次转码，可选截取视频第 N 秒静帧作封面）。
    #[default]
    AudioOnly,
    /// 同时保留最高音质原轨作为曲库主音频 + 同目录 `<曲名>.mv.mp4` 伴随视频。
    AudioWithMv,
}

impl MediaDownloadMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AudioOnly => "audio_only",
            Self::AudioWithMv => "audio_with_mv",
        }
    }

    pub fn from_db(raw: &str) -> Self {
        if raw == "audio_with_mv" {
            Self::AudioWithMv
        } else {
            Self::AudioOnly
        }
    }
}

/// 宿主机外部下载工具链可用状态与默认隔离下载根信息。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DownloaderStatusResponse {
    /// `yt-dlp` 是否可用。
    pub ytdlp_available: bool,
    /// `yt-dlp` 版本号。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ytdlp_version: Option<String>,
    /// `yt-dlp` 生效来源（`configured` / `managed` / `system_path` / `missing`）。
    pub ytdlp_source: ToolSource,
    /// `yt-dlp` 当前解析路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ytdlp_path: Option<String>,
    /// 是否已在 `{data_dir}/tools/` 安装托管版 `yt-dlp`。
    pub ytdlp_managed_installed: bool,
    /// `ffmpeg` 是否可用（用于无损转封装、截帧封面与音视频合并）。
    pub ffmpeg_available: bool,
    /// `ffmpeg` 版本摘要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ffmpeg_version: Option<String>,
    /// `ffmpeg` 生效来源。
    pub ffmpeg_source: ToolSource,
    /// `ffmpeg` 当前解析路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ffmpeg_path: Option<String>,
    /// 默认独立下载收歌目录路径（`{data_dir}/downloads`，与现有曲库物理隔离）。
    pub default_download_dir: String,
    /// 默认独立下载曲库根 ID（自动登记为「下载收歌」可写曲库根）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_root_id: Option<i64>,
}

/// 预解析发现的单个字幕轨。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DownloadSubtitleTrack {
    /// 字幕语言代码（传入 `yt-dlp --sub-langs`，如 `zh-CN` / `ai-zh` / `ja`）。
    pub lang: String,
    /// 展示标签。
    pub label: String,
    /// 是否为平台自动生成字幕。
    pub auto_generated: bool,
}

/// 预解析发现的分 P / 合集单条视频项。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DownloadProbeEntry {
    /// 序号（从 1 开始）。
    pub index: usize,
    /// 单条视频 URL。
    pub url: String,
    /// 平台视频 ID（如 BV 号或 YouTube ID）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// 标题。
    pub title: String,
    /// UP 主 / 频道名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploader: Option<String>,
    /// 时长（秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    /// 缩略图封面 URL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
}

/// 链接预解析响应。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DownloadProbeResponse {
    /// 规范化来源平台（`bilibili` / `youtube` / extractor 名）。
    pub source_platform: String,
    /// 原始链接。
    pub url: String,
    /// 标题（合集名或单视频标题）。
    pub title: String,
    /// UP 主 / 频道名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uploader: Option<String>,
    /// 缩略图封面 URL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_url: Option<String>,
    /// 单视频时长（秒）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    /// 平台视频 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// 是否为分 P / 合集 / 播放列表。
    pub is_playlist: bool,
    /// 是否支持 B 站弹幕下载。
    pub has_danmaku: bool,
    /// 可用字幕轨列表（已排除 `danmaku`）。
    pub subtitles: Vec<DownloadSubtitleTrack>,
    /// 可勾选下载的条目列表（单视频也包含 1 项，统一前端处理）。
    pub entries: Vec<DownloadProbeEntry>,
}

/// 单项下载执行参数（持久化在 `media_download_tasks.options_json`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadExecutionSpec {
    pub url: String,
    pub source_platform: String,
    pub source_id: Option<String>,
    pub mode: MediaDownloadMode,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub uploader: Option<String>,
    pub target_dir: PathBuf,
    /// 可选截取视频第 N 秒画面作为封面（`None` 时使用视频原始缩略图）。
    #[serde(default)]
    pub cover_frame_seconds: Option<f64>,
    /// 可选将指定语言字幕转为 `.lrc` 歌词。
    #[serde(default)]
    pub subtitle_lang: Option<String>,
    /// 是否为 B 站曲目保存 `.danmaku.xml` 弹幕伴随文件。
    #[serde(default)]
    pub save_danmaku: bool,
    /// 入库后是否置 `scrape_locked = 1` 防止自动刮削覆盖封面/艺人。
    #[serde(default = "default_true")]
    pub lock_auto_scrape: bool,
    /// 附加自定义字段（如 `series=OST`）。
    #[serde(default)]
    pub custom_fields: BTreeMap<String, String>,
    /// 可选显式代理 URL（留空走环境默认）。
    #[serde(default)]
    pub proxy_url: Option<String>,
}

fn default_true() -> bool {
    true
}

/// 单项下载完成产物路径。
#[derive(Debug, Clone)]
pub struct DownloadOutputFiles {
    pub audio_path: PathBuf,
    pub cover_path: Option<PathBuf>,
    pub mv_path: Option<PathBuf>,
    pub danmaku_path: Option<PathBuf>,
    pub lyrics_path: Option<PathBuf>,
}

/// 校验外部 URL 仅允许 `http://` 或 `https://`（禁止本地路径或 `-` 开头参数注入）。
pub fn validate_download_url(raw: &str) -> MeloResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return Err(MeloError::Message("download_url_invalid".to_string()));
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| MeloError::Message("download_url_invalid".to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(MeloError::Message(
            "download_url_must_be_http_or_https".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// 从统一外部工具链探测快照组装下载中心状态响应。
pub fn build_downloader_status(
    tools: &SystemToolsResponse,
    default_download_dir: &Path,
    default_root_id: Option<i64>,
) -> DownloaderStatusResponse {
    DownloaderStatusResponse {
        ytdlp_available: tools.ytdlp.available,
        ytdlp_version: tools.ytdlp.version.clone(),
        ytdlp_source: tools.ytdlp.source,
        ytdlp_path: tools.ytdlp.path.clone(),
        ytdlp_managed_installed: tools.ytdlp.managed_installed,
        ffmpeg_available: tools.ffmpeg.available,
        ffmpeg_version: tools.ffmpeg.version.clone(),
        ffmpeg_source: tools.ffmpeg.source,
        ffmpeg_path: tools.ffmpeg.path.clone(),
        default_download_dir: default_download_dir.to_string_lossy().into_owned(),
        default_root_id,
    }
}

/// 使用已解析的 `yt-dlp --dump-single-json` 预解析视频/合集元数据、分 P、字幕轨与弹幕支持情况。
pub async fn probe_media_url(
    raw_url: &str,
    ytdlp_bin: &Path,
    proxy_url: Option<&str>,
) -> MeloResult<DownloadProbeResponse> {
    let url = validate_download_url(raw_url)?;
    let mut cmd = Command::new(ytdlp_bin);
    cmd.args([
        "--dump-single-json",
        "--no-warnings",
        "--flat-playlist",
        "--skip-download",
    ]);
    if let Some(proxy) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.args(["--proxy", proxy]);
    }
    cmd.arg("--").arg(&url);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let output = timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| MeloError::Message("yt_dlp_probe_timeout".to_string()))?
        .map_err(|err| MeloError::Message(format!("yt_dlp_spawn_failed: {err}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("yt-dlp probe failed");
        return Err(MeloError::Message(format!("yt_dlp_probe_failed: {msg}")));
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|err| MeloError::Message(format!("yt_dlp_probe_invalid_json: {err}")))?;

    Ok(parse_probe_json(&url, &json))
}

fn normalize_platform(extractor: Option<&str>, url: &str) -> String {
    let raw = extractor.unwrap_or_default().to_ascii_lowercase();
    if raw.contains("bilibili")
        || url.to_ascii_lowercase().contains("bilibili.com")
        || url.to_ascii_lowercase().contains("b23.tv")
    {
        "bilibili".to_string()
    } else if raw.contains("youtube")
        || url.to_ascii_lowercase().contains("youtube.com")
        || url.to_ascii_lowercase().contains("youtu.be")
    {
        "youtube".to_string()
    } else if !raw.is_empty() {
        raw.split(':').next().unwrap_or("web").to_string()
    } else {
        "web".to_string()
    }
}

fn parse_probe_json(orig_url: &str, json: &serde_json::Value) -> DownloadProbeResponse {
    let extractor = json
        .get("extractor_key")
        .or_else(|| json.get("extractor"))
        .and_then(|v| v.as_str());
    let platform = normalize_platform(extractor, orig_url);
    let title = json
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("未命名曲目")
        .trim()
        .to_string();
    let uploader = json
        .get("uploader")
        .or_else(|| json.get("channel"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let thumbnail_url = json
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let duration_seconds = json.get("duration").and_then(|v| v.as_f64());
    let source_id = json.get("id").and_then(|v| v.as_str()).map(str::to_string);

    let mut has_danmaku = platform == "bilibili";
    let mut subtitles = Vec::new();
    let mut seen_langs = std::collections::BTreeSet::new();

    if let Some(subs) = json.get("subtitles").and_then(|v| v.as_object()) {
        for (lang, _) in subs {
            if lang.eq_ignore_ascii_case("danmaku") {
                has_danmaku = true;
                continue;
            }
            if seen_langs.insert(lang.clone()) {
                subtitles.push(DownloadSubtitleTrack {
                    lang: lang.clone(),
                    label: format!("{lang}（人工字幕）"),
                    auto_generated: false,
                });
            }
        }
    }
    if let Some(auto_subs) = json.get("automatic_captions").and_then(|v| v.as_object()) {
        for (lang, _) in auto_subs {
            if lang.eq_ignore_ascii_case("danmaku") {
                has_danmaku = true;
                continue;
            }
            if seen_langs.insert(lang.clone()) && subtitles.len() < 16 {
                subtitles.push(DownloadSubtitleTrack {
                    lang: lang.clone(),
                    label: format!("{lang}（自动字幕）"),
                    auto_generated: true,
                });
            }
        }
    }

    let raw_entries = json.get("entries").and_then(|v| v.as_array());
    let is_playlist = raw_entries.is_some_and(|arr| !arr.is_empty());
    let entries = if let Some(arr) = raw_entries.filter(|a| !a.is_empty()) {
        arr.iter()
            .enumerate()
            .filter_map(|(idx, e)| {
                let entry_url = e
                    .get("webpage_url")
                    .or_else(|| e.get("url"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())?;
                let full_url =
                    if entry_url.starts_with("http://") || entry_url.starts_with("https://") {
                        entry_url.to_string()
                    } else if platform == "youtube" {
                        format!("https://www.youtube.com/watch?v={entry_url}")
                    } else {
                        orig_url.to_string()
                    };
                Some(DownloadProbeEntry {
                    index: idx + 1,
                    url: full_url,
                    source_id: e.get("id").and_then(|v| v.as_str()).map(str::to_string),
                    title: e
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&format!("Part {}", idx + 1))
                        .trim()
                        .to_string(),
                    uploader: e
                        .get("uploader")
                        .or_else(|| e.get("channel"))
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .or_else(|| uploader.clone()),
                    duration_seconds: e.get("duration").and_then(|v| v.as_f64()),
                    thumbnail_url: e
                        .get("thumbnail")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .or_else(|| thumbnail_url.clone()),
                })
            })
            .collect()
    } else {
        vec![DownloadProbeEntry {
            index: 1,
            url: json
                .get("webpage_url")
                .and_then(|v| v.as_str())
                .unwrap_or(orig_url)
                .to_string(),
            source_id: source_id.clone(),
            title: title.clone(),
            uploader: uploader.clone(),
            duration_seconds,
            thumbnail_url: thumbnail_url.clone(),
        }]
    };

    DownloadProbeResponse {
        source_platform: platform,
        url: orig_url.to_string(),
        title,
        uploader,
        thumbnail_url,
        duration_seconds,
        source_id,
        is_playlist,
        has_danmaku,
        subtitles,
        entries,
    }
}

/// 将曲目标题/艺人清理为跨平台安全文件名（无路径穿越与非法字符）。
pub fn sanitize_file_stem(title: &str, artist: Option<&str>) -> String {
    let base = match artist.map(str::trim).filter(|s| !s.is_empty()) {
        Some(a) => format!("{title} - {a}"),
        None => title.to_string(),
    };
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => ' ',
            other => other,
        })
        .collect();
    let compact = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(['.', ' '])
        .to_string();
    let truncated: String = compact.chars().take(120).collect();
    if truncated.is_empty() {
        "melo_download".to_string()
    } else {
        truncated
    }
}

/// 在临时目录中执行最高音质原轨下载、可选 MV 伴随下载、封面/截帧、字幕转 LRC 与 B 站弹幕下载，
/// 最终原子落盘至 `spec.target_dir`。
pub async fn run_ytdlp_download<F>(
    spec: &DownloadExecutionSpec,
    task_id: &str,
    ytdlp_bin: &Path,
    ffmpeg_bin: &Path,
    mut on_phase: F,
) -> MeloResult<DownloadOutputFiles>
where
    F: FnMut(&'static str, u8),
{
    let url = validate_download_url(&spec.url)?;
    tokio::fs::create_dir_all(&spec.target_dir)
        .await
        .map_err(|err| MeloError::Message(format!("download_target_dir_failed: {err}")))?;

    let staging = spec.target_dir.join(format!(".melo-dl-tmp-{task_id}"));
    tokio::fs::create_dir_all(&staging)
        .await
        .map_err(|err| MeloError::Message(format!("download_staging_create_failed: {err}")))?;

    let result =
        run_ytdlp_download_inner(spec, &url, &staging, ytdlp_bin, ffmpeg_bin, &mut on_phase).await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    result
}

fn attach_ffmpeg_location(cmd: &mut Command, ffmpeg_bin: &Path) {
    if ffmpeg_bin.is_absolute() {
        cmd.arg("--ffmpeg-location").arg(ffmpeg_bin);
    }
}

async fn run_ytdlp_download_inner<F>(
    spec: &DownloadExecutionSpec,
    url: &str,
    staging: &Path,
    ytdlp_bin: &Path,
    ffmpeg_bin: &Path,
    on_phase: &mut F,
) -> MeloResult<DownloadOutputFiles>
where
    F: FnMut(&'static str, u8),
{
    let stem = pick_unique_stem(
        &spec.target_dir,
        &sanitize_file_stem(&spec.title, spec.artist.as_deref()),
    );
    let proxy = spec
        .proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    // 1. 下载最高音质原轨 + 缩略图（绝不二次有损重编码）
    on_phase("downloading_audio", 15);
    let audio_tpl = staging.join("audio.%(ext)s");
    let mut audio_cmd = Command::new(ytdlp_bin);
    attach_ffmpeg_location(&mut audio_cmd, ffmpeg_bin);
    audio_cmd.args([
        "-f",
        "bestaudio/best",
        "--no-playlist",
        "--no-part",
        "--no-warnings",
        "--write-thumbnail",
        "--convert-thumbnails",
        "jpg",
        "-o",
    ]);
    audio_cmd.arg(&audio_tpl);
    if let Some(p) = proxy {
        audio_cmd.args(["--proxy", p]);
    }
    audio_cmd.arg("--").arg(url);
    run_checked_command(&mut audio_cmd, Duration::from_secs(600), "yt_dlp_audio").await?;

    let raw_audio = find_staging_file(staging, "audio.", &["jpg", "jpeg", "png", "webp", "json"])
        .ok_or_else(|| MeloError::Message("yt_dlp_audio_file_missing".to_string()))?;
    let raw_ext = raw_audio
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("m4a")
        .to_ascii_lowercase();

    on_phase("remuxing_audio", 45);
    let audio_path =
        finalize_lossless_audio(&raw_audio, &raw_ext, &spec.target_dir, &stem, ffmpeg_bin).await?;

    // 2. 可选：下载 MV 伴随视频（<stem>.mv.mp4）
    let mut mv_path = None;
    if spec.mode == MediaDownloadMode::AudioWithMv {
        on_phase("downloading_mv", 60);
        let mv_tpl = staging.join("mv.%(ext)s");
        let mut mv_cmd = Command::new(ytdlp_bin);
        attach_ffmpeg_location(&mut mv_cmd, ffmpeg_bin);
        mv_cmd.args([
            "-f",
            "bestvideo[ext=mp4]+bestaudio[ext=m4a]/bestvideo+bestaudio/best",
            "--merge-output-format",
            "mp4",
            "--no-playlist",
            "--no-part",
            "--no-warnings",
            "-o",
        ]);
        mv_cmd.arg(&mv_tpl);
        if let Some(p) = proxy {
            mv_cmd.args(["--proxy", p]);
        }
        mv_cmd.arg("--").arg(url);
        run_checked_command(&mut mv_cmd, Duration::from_secs(900), "yt_dlp_mv").await?;

        if let Some(raw_mv) = find_staging_file(staging, "mv.", &["jpg", "jpeg", "png", "webp"]) {
            let mv_ext = raw_mv
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp4")
                .to_ascii_lowercase();
            let final_mv = spec.target_dir.join(format!("{stem}.mv.{mv_ext}"));
            move_file_atomic(&raw_mv, &final_mv).await?;
            mv_path = Some(final_mv);
        }
    }

    // 3. 封面：优先按用户指定秒数截取视频静帧，否则使用视频原始高清缩略图
    on_phase("extracting_cover", 75);
    let cover_dest = spec.target_dir.join(format!("{stem}.jpg"));
    let mut cover_path = None;
    if let Some(frame_sec) = spec
        .cover_frame_seconds
        .filter(|s| s.is_finite() && *s >= 0.0)
        && capture_video_frame_cover(
            url,
            mv_path.as_deref(),
            frame_sec,
            proxy,
            &cover_dest,
            ytdlp_bin,
            ffmpeg_bin,
        )
        .await
        .is_ok()
    {
        cover_path = Some(cover_dest.clone());
    }
    if cover_path.is_none()
        && let Some(thumb) =
            find_staging_file_with_exts(staging, "audio.", &["jpg", "jpeg", "png", "webp"])
    {
        let thumb_ext = thumb
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("jpg")
            .to_ascii_lowercase();
        let final_thumb = spec.target_dir.join(format!("{stem}.{thumb_ext}"));
        move_file_atomic(&thumb, &final_thumb).await?;
        cover_path = Some(final_thumb);
    }

    // 4. 可选：字幕转标准 LRC 歌词（<stem>.lrc）
    let mut lyrics_path = None;
    if let Some(lang) = spec
        .subtitle_lang
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        on_phase("converting_subtitles", 82);
        let sub_tpl = staging.join("sub.%(ext)s");
        let mut sub_cmd = Command::new(ytdlp_bin);
        sub_cmd.args([
            "--skip-download",
            "--write-subs",
            "--write-auto-subs",
            "--sub-langs",
            lang,
            "--no-playlist",
            "--no-warnings",
            "-o",
        ]);
        sub_cmd.arg(&sub_tpl);
        if let Some(p) = proxy {
            sub_cmd.args(["--proxy", p]);
        }
        sub_cmd.arg("--").arg(url);
        if run_checked_command(&mut sub_cmd, Duration::from_secs(60), "yt_dlp_subs")
            .await
            .is_ok()
            && let Some(sub_file) = find_staging_file_with_exts(
                staging,
                "sub.",
                &["srt", "vtt", "json", "json3", "bcc"],
            )
            && let Ok(raw_sub) = tokio::fs::read_to_string(&sub_file).await
        {
            let ext = sub_file
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("srt");
            if let Some(lrc_text) = subtitle_to_lrc(&raw_sub, ext) {
                let final_lrc = spec.target_dir.join(format!("{stem}.lrc"));
                tokio::fs::write(&final_lrc, lrc_text)
                    .await
                    .map_err(|err| MeloError::Message(format!("write_lrc_failed: {err}")))?;
                lyrics_path = Some(final_lrc);
            }
        }
    }

    // 5. 可选：B 站弹幕保存为 <stem>.danmaku.xml
    let mut danmaku_path = None;
    if spec.save_danmaku && spec.source_platform == "bilibili" {
        on_phase("downloading_danmaku", 90);
        let dm_tpl = staging.join("dm.%(ext)s");
        let mut dm_cmd = Command::new(ytdlp_bin);
        dm_cmd.args([
            "--skip-download",
            "--write-subs",
            "--sub-langs",
            "danmaku",
            "--no-playlist",
            "--no-warnings",
            "-o",
        ]);
        dm_cmd.arg(&dm_tpl);
        if let Some(p) = proxy {
            dm_cmd.args(["--proxy", p]);
        }
        dm_cmd.arg("--").arg(url);
        if run_checked_command(&mut dm_cmd, Duration::from_secs(60), "yt_dlp_danmaku")
            .await
            .is_ok()
            && let Some(dm_file) = find_staging_file_with_exts(staging, "dm.", &["xml"])
        {
            let final_dm = spec.target_dir.join(format!("{stem}.danmaku.xml"));
            move_file_atomic(&dm_file, &final_dm).await?;
            danmaku_path = Some(final_dm);
        }
    }

    Ok(DownloadOutputFiles {
        audio_path,
        cover_path,
        mv_path,
        danmaku_path,
        lyrics_path,
    })
}

/// 保持最高音质原轨零二次转码：
/// - `.m4a` / `.opus` / `.flac` / `.mp3` / `.ogg` / `.aac` / `.wav` 直接原子移动；
/// - `.webm`（通常为 Opus 音轨）用 `ffmpeg -c:a copy` 无损解封装为 `.opus`；
/// - `.mp4`（仅含音视频合一轨时）用 `ffmpeg -vn -c:a copy` 无损提取 `.m4a`。
async fn finalize_lossless_audio(
    raw_audio: &Path,
    raw_ext: &str,
    target_dir: &Path,
    stem: &str,
    ffmpeg_bin: &Path,
) -> MeloResult<PathBuf> {
    match raw_ext {
        "m4a" | "opus" | "flac" | "mp3" | "ogg" | "aac" | "wav" => {
            let dest = target_dir.join(format!("{stem}.{raw_ext}"));
            move_file_atomic(raw_audio, &dest).await?;
            Ok(dest)
        }
        "webm" => {
            let dest = target_dir.join(format!("{stem}.opus"));
            let mut cmd = Command::new(ffmpeg_bin);
            cmd.args(["-y", "-i"])
                .arg(raw_audio)
                .args(["-vn", "-c:a", "copy"])
                .arg(&dest);
            if run_checked_command(&mut cmd, Duration::from_secs(120), "ffmpeg_remux_opus")
                .await
                .is_ok()
            {
                return Ok(dest);
            }
            let fallback = target_dir.join(format!("{stem}.m4a"));
            let mut fb = Command::new(ffmpeg_bin);
            fb.args(["-y", "-i"])
                .arg(raw_audio)
                .args(["-vn", "-c:a", "aac", "-b:a", "256k"])
                .arg(&fallback);
            run_checked_command(&mut fb, Duration::from_secs(180), "ffmpeg_fallback_m4a").await?;
            Ok(fallback)
        }
        _ => {
            let dest = target_dir.join(format!("{stem}.m4a"));
            let mut cmd = Command::new(ffmpeg_bin);
            cmd.args(["-y", "-i"])
                .arg(raw_audio)
                .args(["-vn", "-c:a", "copy"])
                .arg(&dest);
            run_checked_command(&mut cmd, Duration::from_secs(120), "ffmpeg_extract_m4a").await?;
            Ok(dest)
        }
    }
}

/// 截取视频第 N 秒高清静帧作为封面（若有本地 MV 直接秒截，否则先向 `yt-dlp -g` 获取视频直链单帧截取）。
async fn capture_video_frame_cover(
    url: &str,
    local_mv: Option<&Path>,
    frame_sec: f64,
    proxy: Option<&str>,
    dest_jpg: &Path,
    ytdlp_bin: &Path,
    ffmpeg_bin: &Path,
) -> MeloResult<()> {
    let ts = format!("{frame_sec:.2}");
    if let Some(mv) = local_mv {
        let mut cmd = Command::new(ffmpeg_bin);
        cmd.args(["-y", "-ss", &ts, "-i"])
            .arg(mv)
            .args(["-frames:v", "1", "-q:v", "2"])
            .arg(dest_jpg);
        return run_checked_command(&mut cmd, Duration::from_secs(30), "ffmpeg_frame_local").await;
    }

    let mut url_cmd = Command::new(ytdlp_bin);
    url_cmd.args([
        "-g",
        "-f",
        "bestvideo[height<=1080]/best",
        "--no-playlist",
        "--no-warnings",
    ]);
    if let Some(p) = proxy {
        url_cmd.args(["--proxy", p]);
    }
    url_cmd.arg("--").arg(url);
    url_cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let out = timeout(Duration::from_secs(30), url_cmd.output())
        .await
        .map_err(|_| MeloError::Message("yt_dlp_frame_url_timeout".to_string()))?
        .map_err(|err| MeloError::Message(err.to_string()))?;
    if !out.status.success() {
        return Err(MeloError::Message("yt_dlp_frame_url_failed".to_string()));
    }
    let stream_url = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
        .ok_or_else(|| MeloError::Message("yt_dlp_frame_url_empty".to_string()))?
        .to_string();

    let mut ff = Command::new(ffmpeg_bin);
    if url.contains("bilibili.com") || url.contains("b23.tv") {
        ff.args(["-headers", "Referer: https://www.bilibili.com/\r\n"]);
    }
    ff.args([
        "-y",
        "-ss",
        &ts,
        "-i",
        &stream_url,
        "-frames:v",
        "1",
        "-q:v",
        "2",
    ])
    .arg(dest_jpg);
    run_checked_command(&mut ff, Duration::from_secs(45), "ffmpeg_frame_remote").await
}

async fn run_checked_command(cmd: &mut Command, limit: Duration, tag: &str) -> MeloResult<()> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let out = timeout(limit, cmd.output())
        .await
        .map_err(|_| MeloError::Message(format!("{tag}_timeout")))?
        .map_err(|err| MeloError::Message(format!("{tag}_spawn_failed: {err}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let tail = stderr
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .unwrap_or("command failed");
        return Err(MeloError::Message(format!("{tag}_failed: {tail}")));
    }
    Ok(())
}

fn find_staging_file(dir: &Path, prefix: &str, exclude_exts: &[&str]) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(prefix) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if exclude_exts.iter().any(|ex| *ex == ext) {
            continue;
        }
        return Some(path);
    }
    None
}

fn find_staging_file_with_exts(dir: &Path, prefix: &str, allow_exts: &[&str]) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(prefix) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if allow_exts.iter().any(|ex| *ex == ext) {
            return Some(path);
        }
    }
    None
}

fn pick_unique_stem(dir: &Path, base: &str) -> String {
    let check_exists = |stem: &str| {
        ["m4a", "opus", "flac", "mp3", "ogg", "wav", "aac"]
            .iter()
            .any(|ext| dir.join(format!("{stem}.{ext}")).exists())
    };
    if !check_exists(base) {
        return base.to_string();
    }
    for n in 2..=999 {
        let candidate = format!("{base} ({n})");
        if !check_exists(&candidate) {
            return candidate;
        }
    }
    format!("{base}_{}", uuid::Uuid::new_v4().simple())
}

async fn move_file_atomic(src: &Path, dst: &Path) -> MeloResult<()> {
    if tokio::fs::rename(src, dst).await.is_ok() {
        return Ok(());
    }
    tokio::fs::copy(src, dst)
        .await
        .map_err(|err| MeloError::Message(format!("download_move_copy_failed: {err}")))?;
    let _ = tokio::fs::remove_file(src).await;
    Ok(())
}
