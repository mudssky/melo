//! CLI 终端人类可读输出渲染层。
//!
//! 设计原则：
//! - 仅在 `OutputFormat::Human`（交互终端默认，或显式 `--format human`）下使用；
//! - JSON / Pretty 模式与 HTTP API 始终保持原始精确数值，确保 Agent 与脚本零破坏；
//! - 统一提供字节（B / KB / MB / GB）、时长（mm:ss）、耗时（ms / s）、千分位与 CJK 宽字符对齐表格。

use std::fmt::Write as _;

use serde_json::Value;

use crate::api::library::{
    FingerprintStatusResponse, LibrarySongDetail, LibrarySongPage, LibraryStatsResponse,
    RecognizeStatusResponse,
};
use crate::core::model::player::PlayerSnapshot;
use crate::domain::library::cover_compress::{CompressCoversResult, CoverLibraryStatsResponse};
use crate::domain::library::fingerprint::{DuplicatesReport, FingerprintJobStatus};
use crate::domain::library::landmark::LandmarkJobStatus;
use crate::domain::library::sidecar::{PackSidecarsResult, SidecarPackPreview};

#[cfg(test)]
mod tests;

pub use crate::cli::human_core::{
    Align, display_width, format_bytes, format_count, format_dimensions, format_duration_secs,
    format_elapsed_ms, format_percent, render_table, truncate_display,
};

/// 将任意 JSON Value 渲染为人类可读的缩进键值视图（用于尚未定制专属模板的命令兜底）。
///
/// 会自动识别字节数、时长秒数、毫秒耗时等语义字段并转换为人类友好单位。
///
/// # 参数
/// - `value`：待渲染 JSON 值
///
/// # 返回值
/// - `String`：缩进清晰的人类可读文本
pub fn render_generic_human(value: &Value) -> String {
    let mut out = String::new();
    write_generic_value(&mut out, value, 0, None);
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

fn is_byte_field(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.ends_with("_bytes")
        || lower == "byte_size"
        || lower == "file_size"
        || lower == "size_bytes"
}

fn is_duration_seconds_field(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.ends_with("_seconds") || lower == "duration_seconds"
}

fn is_elapsed_ms_field(key: &str) -> bool {
    key.eq_ignore_ascii_case("elapsed_ms")
}

fn format_scalar_for_key(key: Option<&str>, val: &Value) -> String {
    match val {
        Value::Null => "-".to_string(),
        Value::Bool(b) => if *b { "是" } else { "否" }.to_string(),
        Value::String(s) => s.clone(),
        Value::Number(num) => {
            if let Some(k) = key {
                if is_byte_field(k)
                    && let Some(u) = num.as_u64()
                {
                    return format_bytes(u);
                }
                if is_elapsed_ms_field(k)
                    && let Some(u) = num.as_u64()
                {
                    return format_elapsed_ms(u);
                }
                if is_duration_seconds_field(k)
                    && let Some(f) = num.as_f64()
                {
                    return format_duration_secs(f);
                }
            }
            if let Some(u) = num.as_u64() {
                if u >= 10_000 {
                    return format_count(u);
                }
                return u.to_string();
            }
            num.to_string()
        }
        _ => val.to_string(),
    }
}

fn write_generic_value(out: &mut String, val: &Value, indent: usize, key: Option<&str>) {
    let pad = " ".repeat(indent);
    match val {
        Value::Object(map) => {
            if map.is_empty() {
                let _ = writeln!(out, "{pad}(空)");
                return;
            }
            for (k, v) in map {
                match v {
                    Value::Object(sub) if !sub.is_empty() => {
                        let _ = writeln!(out, "{pad}{k}:");
                        write_generic_value(out, v, indent + 2, Some(k));
                    }
                    Value::Array(arr) => {
                        if arr.is_empty() {
                            let _ = writeln!(out, "{pad}{k}: (空)");
                        } else if arr.iter().all(|item| !item.is_object() && !item.is_array()) {
                            let joined: Vec<String> = arr
                                .iter()
                                .map(|item| format_scalar_for_key(None, item))
                                .collect();
                            let _ = writeln!(out, "{pad}{k}: {}", joined.join(", "));
                        } else {
                            let _ = writeln!(out, "{pad}{k} ({}):", arr.len());
                            for (idx, item) in arr.iter().enumerate() {
                                let _ = writeln!(out, "{pad}  [{}]", idx + 1);
                                write_generic_value(out, item, indent + 4, None);
                            }
                        }
                    }
                    _ => {
                        let _ = writeln!(out, "{pad}{k}: {}", format_scalar_for_key(Some(k), v));
                    }
                }
            }
        }
        Value::Array(arr) => {
            if arr.is_empty() {
                let _ = writeln!(out, "{pad}(空)");
                return;
            }
            for (idx, item) in arr.iter().enumerate() {
                if item.is_object() || item.is_array() {
                    let _ = writeln!(out, "{pad}[{}]", idx + 1);
                    write_generic_value(out, item, indent + 2, None);
                } else {
                    let _ = writeln!(out, "{pad}- {}", format_scalar_for_key(key, item));
                }
            }
        }
        _ => {
            let _ = writeln!(out, "{pad}{}", format_scalar_for_key(key, val));
        }
    }
}

/// 渲染 `melo library covers stats` 人类可读报告。
///
/// # 参数
/// - `stats`：封面统计响应
///
/// # 返回值
/// - `String`：终端排版文本
pub fn render_cover_stats(stats: &CoverLibraryStatsResponse) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "曲库封面统计（超大阈值 >= {}）",
        format_bytes(stats.min_bytes)
    );
    let _ = writeln!(
        out,
        "  总曲目: {} 首 · 有封面: {} 首 ({}) · 无封面: {} 首",
        format_count(stats.total_songs),
        format_count(stats.songs_with_artwork),
        format_percent(stats.songs_with_artwork, stats.total_songs),
        format_count(stats.songs_without_artwork),
    );
    let _ = writeln!(
        out,
        "  超大封面: {} 首 · 共占用 {}{}",
        format_count(stats.oversized_count),
        format_bytes(stats.oversized_total_bytes),
        if stats.backfilled_count > 0 {
            format!(
                " · 本次回填元数据 {} 条",
                format_count(stats.backfilled_count)
            )
        } else {
            String::new()
        }
    );

    if !stats.by_format.is_empty() {
        out.push_str("\n按格式分布:\n");
        let rows: Vec<Vec<String>> = stats
            .by_format
            .iter()
            .map(|b| {
                vec![
                    b.source_kind.clone(),
                    b.mime.clone(),
                    format_count(b.count),
                    format_bytes(b.total_bytes),
                    format_bytes(b.avg_bytes),
                ]
            })
            .collect();
        out.push_str(&render_table(
            &[
                ("来源", Align::Left),
                ("格式", Align::Left),
                ("数量", Align::Right),
                ("总大小", Align::Right),
                ("平均大小", Align::Right),
            ],
            &rows,
            "  ",
        ));
        out.push('\n');
    }

    let sb = &stats.size_buckets;
    let _ = writeln!(
        out,
        "\n体积分档:\n  <200 KB: {} · 200~500 KB: {} · 500 KB~1 MB: {} · 1~2 MB: {} · >=2 MB: {}",
        format_count(sb.under_200kb),
        format_count(sb.kb_200_to_500),
        format_count(sb.kb_500_to_1mb),
        format_count(sb.mb_1_to_2),
        format_count(sb.over_2mb),
    );

    if !stats.top_oversized.is_empty() {
        let _ = writeln!(out, "\nTop {} 超大封面:", stats.top_oversized.len());
        let rows: Vec<Vec<String>> = stats
            .top_oversized
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                vec![
                    format!("#{}", idx + 1),
                    format!("{}", item.song_id),
                    format_bytes(item.byte_size),
                    item.audio_format
                        .as_deref()
                        .unwrap_or("-")
                        .to_ascii_uppercase(),
                    short_mime(item.mime.as_deref()),
                    format_dimensions(item.width, item.height),
                    truncate_display(&item.title, 44),
                ]
            })
            .collect();
        out.push_str(&render_table(
            &[
                ("排名", Align::Right),
                ("ID", Align::Right),
                ("大小", Align::Right),
                ("音频", Align::Left),
                ("图片", Align::Left),
                ("分辨率", Align::Right),
                ("曲目", Align::Left),
            ],
            &rows,
            "  ",
        ));
    }

    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// 渲染 `melo library covers compress` 人类可读报告。
///
/// # 参数
/// - `res`：压缩预览或执行结果
///
/// # 返回值
/// - `String`：终端排版文本
pub fn render_cover_compress(res: &CompressCoversResult) -> String {
    let mut out = String::new();
    let mode_label = if res.dry_run {
        "内嵌封面压缩预览（dry-run，未修改原音频）"
    } else {
        "内嵌封面压缩完成"
    };
    let _ = writeln!(out, "{mode_label}");
    let _ = writeln!(
        out,
        "  已扫描: {} 首 · 达标候选: {} 首 · {} {} 首",
        format_count(res.scanned_songs as u64),
        format_count(res.candidate_songs as u64),
        if res.dry_run {
            "计划压缩:"
        } else {
            "成功压缩:"
        },
        format_count(res.compressed_songs as u64),
    );
    let _ = writeln!(
        out,
        "  体积变化: {} -> {}（{} {}，{}）",
        format_bytes(res.original_total_bytes),
        format_bytes(res.compressed_total_bytes),
        if res.dry_run {
            "预计节省"
        } else {
            "已节省"
        },
        format_bytes(res.saved_bytes),
        format_percent(res.saved_bytes, res.original_total_bytes),
    );

    let mut skips = Vec::new();
    if res.skipped_read_only > 0 {
        skips.push(format!("只读跳过 {}", res.skipped_read_only));
    }
    if res.skipped_not_smaller > 0 {
        skips.push(format!("未变小跳过 {}", res.skipped_not_smaller));
    }
    if res.skipped_unsupported > 0 {
        skips.push(format!("格式不支持 {}", res.skipped_unsupported));
    }
    if res.error_count > 0 {
        skips.push(format!("失败 {}", res.error_count));
    }
    if !skips.is_empty() {
        let _ = writeln!(out, "  跳过/异常: {}", skips.join(" · "));
    }

    if !res.items.is_empty() {
        let show_limit = 30usize;
        let showing = res.items.len().min(show_limit);
        let _ = writeln!(out, "\n明细（显示前 {showing} / {} 条）:", res.items.len());
        let rows: Vec<Vec<String>> = res
            .items
            .iter()
            .take(show_limit)
            .map(|item| {
                let status = match item.status.as_str() {
                    "compressed" => "已压缩",
                    "would_compress" => "待压缩",
                    "skipped_read_only" => "只读跳过",
                    "skipped_not_smaller" => "未变小",
                    "skipped_unsupported" => "不支持",
                    "skipped_animated_gif" => "动图跳过",
                    "error" => "失败",
                    other => other,
                };
                let fmt_change = match item.new_mime.as_deref() {
                    Some(new_m) => format!(
                        "{}->{}",
                        short_mime(item.original_mime.as_deref()),
                        short_mime(Some(new_m))
                    ),
                    None => short_mime(item.original_mime.as_deref()),
                };
                let size_change = if item.new_bytes < item.original_bytes {
                    format!(
                        "{} -> {}",
                        format_bytes(item.original_bytes),
                        format_bytes(item.new_bytes)
                    )
                } else {
                    format_bytes(item.original_bytes)
                };
                vec![
                    item.song_id.to_string(),
                    status.to_string(),
                    fmt_change,
                    size_change,
                    format_dimensions(
                        item.new_width.or(item.original_width),
                        item.new_height.or(item.original_height),
                    ),
                    truncate_display(&item.title, 36),
                ]
            })
            .collect();
        out.push_str(&render_table(
            &[
                ("ID", Align::Right),
                ("状态", Align::Left),
                ("格式", Align::Left),
                ("体积变化", Align::Right),
                ("尺寸", Align::Right),
                ("曲目", Align::Left),
            ],
            &rows,
            "  ",
        ));
        if res.items.len() > show_limit {
            let _ = write!(
                out,
                "\n  … 其余 {} 条已省略（加 --format json 查看完整列表）",
                res.items.len() - show_limit
            );
        }
    }

    if res.dry_run && res.compressed_songs > 0 {
        out.push_str("\n\n提示: 确认无误后追加 --apply 执行正式原子写回。");
    }

    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// 渲染 `melo library stats` 人类可读摘要。
pub fn render_library_stats(stats: &LibraryStatsResponse) -> String {
    format!(
        "曲库总览\n  曲目: {} 首 · 艺人: {} 位 · 专辑: {} 张 · 红心喜欢: {} 首",
        format_count(stats.songs),
        format_count(stats.artists),
        format_count(stats.albums),
        format_count(stats.favorites),
    )
}

/// 渲染 `melo library list` / `melo library search` 分页曲目表格。
pub fn render_song_page(page: &LibrarySongPage) -> String {
    let mut out = String::new();
    let end = (page.offset as usize + page.items.len()).min(page.total);
    let start = if page.items.is_empty() {
        0
    } else {
        page.offset as usize + 1
    };
    let _ = writeln!(
        out,
        "曲目列表（第 {start}-{end} 条 / 共 {} 首）",
        format_count(page.total as u64)
    );
    if page.items.is_empty() {
        out.push_str("  (无匹配曲目)");
        return out;
    }
    let rows: Vec<Vec<String>> = page
        .items
        .iter()
        .map(|s| {
            let dur = s
                .duration_seconds
                .map(format_duration_secs)
                .unwrap_or_else(|| "-".to_string());
            let fav = if s.is_favorite { "♥" } else { "" };
            vec![
                s.id.to_string(),
                truncate_display(&s.title, 34),
                truncate_display(s.artist.as_deref().unwrap_or("-"), 22),
                truncate_display(s.album.as_deref().unwrap_or("-"), 22),
                dur,
                fav.to_string(),
            ]
        })
        .collect();
    out.push_str(&render_table(
        &[
            ("ID", Align::Right),
            ("标题", Align::Left),
            ("艺人", Align::Left),
            ("专辑", Align::Left),
            ("时长", Align::Right),
            ("", Align::Left),
        ],
        &rows,
        "  ",
    ));
    out
}

/// 渲染 `melo library show <id>` 单曲详情。
pub fn render_song_detail(song: &LibrarySongDetail) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "#{} {}", song.id, song.title);
    let _ = writeln!(
        out,
        "  艺人: {} · 专辑: {}",
        song.artist.as_deref().unwrap_or("-"),
        song.album.as_deref().unwrap_or("-")
    );
    let mut specs = Vec::new();
    if let Some(fmt) = song.format.as_deref() {
        specs.push(fmt.to_ascii_uppercase());
    }
    if let Some(br) = song.bitrate {
        specs.push(format!("{br} kbps"));
    }
    if let Some(sr) = song.sample_rate {
        specs.push(format!("{:.1} kHz", f64::from(sr) / 1000.0));
    }
    if let Some(dur) = song.duration_seconds {
        specs.push(format_duration_secs(dur));
    }
    let _ = writeln!(
        out,
        "  规格: {} · 歌词: {} · 收藏: {} · 评分: {}",
        if specs.is_empty() {
            "-".to_string()
        } else {
            specs.join(" · ")
        },
        song.lyrics_source_kind,
        if song.is_favorite { "是" } else { "否" },
        if song.rating > 0 {
            format!("{:.1}★", f64::from(song.rating) / 2.0)
        } else {
            "未评分".to_string()
        },
    );
    if !song.tags.is_empty() {
        let names: Vec<&str> = song.tags.iter().map(|t| t.name.as_str()).collect();
        let _ = writeln!(out, "  标签: {}", names.join(", "));
    }
    let _ = write!(
        out,
        "  路径: {}{}",
        song.path,
        if song.read_only { "（只读）" } else { "" }
    );
    out
}

/// 渲染 `melo library recognize status` 离线听歌识曲索引状态。
pub fn render_recognize_status(resp: &RecognizeStatusResponse) -> String {
    let cov = &resp.coverage;
    let mut out = String::new();
    let _ = writeln!(out, "离线听歌识曲索引（Landmark 星座图）");
    let _ = writeln!(
        out,
        "  覆盖率: {} / {} 首 ({}) · 待补算: {} 首 · 过期: {} 首",
        format_count(cov.indexed_songs),
        format_count(cov.total_songs),
        format_percent(cov.indexed_songs, cov.total_songs),
        format_count(cov.missing_songs),
        format_count(cov.stale_songs),
    );
    let _ = writeln!(
        out,
        "  特征点: {} · 本地索引占用: {} · 运行中: {}",
        format_count(cov.total_landmarks),
        format_bytes(cov.index_bytes),
        if resp.running { "是" } else { "否" }
    );
    if let Some(job) = &resp.job {
        let status = match job.status {
            LandmarkJobStatus::Idle => "空闲",
            LandmarkJobStatus::Running => "构建中",
            LandmarkJobStatus::Completed => "已完成",
            LandmarkJobStatus::Cancelled => "已取消",
            LandmarkJobStatus::Failed => "失败",
        };
        let _ = writeln!(
            out,
            "  最近任务: {status} · 进度 {}/{} · 新增 {} · 跳过 {} · 失败 {} · 耗时 {}",
            format_count(job.processed),
            format_count(job.total),
            format_count(job.indexed),
            format_count(job.skipped),
            format_count(job.failed),
            format_elapsed_ms(job.elapsed_ms),
        );
        if let Some(err) = job.last_error.as_deref() {
            let _ = writeln!(out, "  最近失败原因: {err}");
        }
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// 渲染 `melo library fingerprint status` 声学指纹状态。
pub fn render_fingerprint_status(resp: &FingerprintStatusResponse) -> String {
    let cov = &resp.coverage;
    let mut out = String::new();
    let _ = writeln!(out, "声学指纹索引（Chromaprint）");
    let _ = writeln!(
        out,
        "  覆盖率: {} / {} 首 ({}) · 标签提取: {} · 本地计算: {} · 待补算: {} · 过期: {}",
        format_count(cov.fingerprinted_songs),
        format_count(cov.total_songs),
        format_percent(cov.fingerprinted_songs, cov.total_songs),
        format_count(cov.tag_source_songs),
        format_count(cov.computed_source_songs),
        format_count(cov.missing_songs),
        format_count(cov.stale_songs),
    );
    let _ = writeln!(out, "  运行中: {}", if resp.running { "是" } else { "否" });
    if let Some(job) = &resp.job {
        let status = match job.status {
            FingerprintJobStatus::Idle => "空闲",
            FingerprintJobStatus::Running => "计算中",
            FingerprintJobStatus::Completed => "已完成",
            FingerprintJobStatus::Cancelled => "已取消",
            FingerprintJobStatus::Failed => "失败",
        };
        let _ = writeln!(
            out,
            "  最近任务: {status} · 进度 {}/{} · 新增 {} · 跳过 {} · 失败 {} · 耗时 {}",
            format_count(job.processed),
            format_count(job.total),
            format_count(job.computed),
            format_count(job.skipped),
            format_count(job.failed),
            format_elapsed_ms(job.elapsed_ms),
        );
        if let Some(err) = job.last_error.as_deref() {
            let _ = writeln!(out, "  最近失败原因: {err}");
        }
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// 渲染 `melo library sidecars scan` 扫描结果。
pub fn render_sidecar_preview(preview: &SidecarPackPreview) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "外置 Sidecar 扫描报告");
    let _ = write!(
        out,
        "  已检查: {} 首 · 命中候选: {} 首（歌词 {} · 封面 {} · 只读跳过 {}）",
        format_count(preview.total_songs_checked as u64),
        format_count(preview.candidate_count as u64),
        format_count(preview.lyrics_sidecar_count as u64),
        format_count(preview.cover_sidecar_count as u64),
        format_count(preview.read_only_count as u64),
    );
    out
}

/// 渲染 `melo library sidecars pack` 打包结果。
pub fn render_sidecar_pack(res: &PackSidecarsResult) -> String {
    let title = if res.dry_run {
        "外置 Sidecar 打包预览（dry-run）"
    } else {
        "外置 Sidecar 打包完成"
    };
    format!(
        "{title}\n  {} {} 首（内嵌歌词 {} · 内嵌封面 {} · 移入回收站 {}）\n  跳过: 只读 {} · 已有内嵌 {} · 失败 {}",
        if res.dry_run {
            "计划内嵌:"
        } else {
            "成功内嵌:"
        },
        format_count(res.packed_songs as u64),
        format_count(res.embedded_lyrics_count as u64),
        format_count(res.embedded_cover_count as u64),
        format_count(res.trashed_files as u64),
        format_count(res.skipped_read_only as u64),
        format_count(res.skipped_existing as u64),
        format_count(res.error_count as u64),
    )
}

/// 渲染 `melo library duplicates` 跨格式查重报告。
pub fn render_duplicates_report(report: &DuplicatesReport) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "曲库查重报告（最低相似度 {:.0}%）",
        report.min_similarity * 100.0
    );
    let _ = writeln!(
        out,
        "  重复分组: {} 组（涉及 {} 首曲目）· 精确哈希 {} · AcoustID {} · 声学指纹 {} · 已忽略配对 {}",
        format_count(report.total_groups as u64),
        format_count(report.total_duplicate_tracks as u64),
        format_count(report.exact_hash_groups as u64),
        format_count(report.acoustid_groups as u64),
        format_count(report.acoustic_groups as u64),
        format_count(report.dismissed_pairs_count as u64),
    );
    for (idx, group) in report.groups.iter().take(15).enumerate() {
        let _ = writeln!(
            out,
            "\n  分组 #{}（相似度 {:.1}%，{} 首）:",
            idx + 1,
            group.similarity * 100.0,
            group.tracks.len()
        );
        for track in &group.tracks {
            let tag = if track.recommended_keep {
                "[推荐保留]"
            } else {
                "          "
            };
            let size = format_bytes(track.file_size.max(0) as u64);
            let fmt = track.format.as_deref().unwrap_or("-").to_ascii_uppercase();
            let _ = writeln!(
                out,
                "    {tag} #{} {:4} {:>9}  {}",
                track.song_id,
                fmt,
                size,
                truncate_display(&track.title, 42)
            );
        }
    }
    if report.groups.len() > 15 {
        let _ = write!(
            out,
            "\n  … 其余 {} 组已省略（加 --format json 查看完整报告）",
            report.groups.len() - 15
        );
    }
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

/// 渲染 `melo status` 当前播放与服务状态。
pub fn render_player_status(snapshot: &PlayerSnapshot, docs_url: &str) -> String {
    let mut out = String::new();
    let state_label = match snapshot.playback_state.as_str() {
        "playing" => "播放中",
        "paused" => "已暂停",
        "stopped" => "已停止",
        "idle" => "空闲",
        other => other,
    };
    let _ = writeln!(
        out,
        "Melo 状态: {state_label}（后端: {}）",
        snapshot.backend_name
    );
    if let Some(song) = &snapshot.current_song {
        let progress = match (snapshot.position_seconds, song.duration_seconds) {
            (Some(pos), Some(dur)) => {
                format!(
                    "{} / {}",
                    format_duration_secs(pos),
                    format_duration_secs(dur)
                )
            }
            (Some(pos), None) => format_duration_secs(pos),
            _ => "-".to_string(),
        };
        let _ = writeln!(
            out,
            "  当前曲目: #{} {} [{}]",
            song.song_id, song.title, progress,
        );
    } else {
        out.push_str("  当前曲目: 无\n");
    }
    let _ = writeln!(
        out,
        "  队列: {} 首 · 音量: {}{}% · 循环: {} · 随机: {}",
        format_count(snapshot.queue_len as u64),
        if snapshot.muted { "静音/" } else { "" },
        snapshot.volume_percent,
        snapshot.repeat_mode,
        if snapshot.shuffle_enabled {
            "开"
        } else {
            "关"
        },
    );
    let _ = write!(out, "  API 文档: {docs_url}");
    out
}

fn short_mime(mime: Option<&str>) -> String {
    match mime.map(|m| m.trim().to_ascii_lowercase()).as_deref() {
        Some("image/jpeg" | "image/jpg") => "JPEG".to_string(),
        Some("image/png") => "PNG".to_string(),
        Some("image/webp") => "WEBP".to_string(),
        Some("image/gif") => "GIF".to_string(),
        Some("image/bmp") => "BMP".to_string(),
        Some(other) => other.to_string(),
        None => "-".to_string(),
    }
}
