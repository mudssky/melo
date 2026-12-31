//! 字幕转 LRC 转换器（SRT / WebVTT / B站 BCC JSON / YouTube JSON3）与 B 站弹幕 XML 解析器，
//! 同时提供基于歌曲音频路径的 `.danmaku.xml` 与 `.mv.mp4` 伴随文件发现工具。

use std::path::{Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// 单条 B 站弹幕记录（前端渲染专用紧凑结构）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct DanmakuItem {
    /// 弹幕出现时间（秒）。
    pub time: f64,
    /// 弹幕模式：`1..=3` 滚动，`4` 底部固定，`5` 顶部固定。
    pub mode: u8,
    /// 字号（常见 18 / 25 / 36）。
    pub size: u8,
    /// RGB 十六进制颜色（如 `"#FFFFFF"`）。
    pub color: String,
    /// 弹幕正文。
    pub text: String,
}

/// 曲目伴随弹幕与 MV 状态响应。
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct SongDanmakuResponse {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 是否存在 `.danmaku.xml` 伴随弹幕文件。
    pub has_danmaku: bool,
    /// 是否存在 `.mv.mp4` 等伴随 MV 视频文件。
    pub has_mv: bool,
    /// 解析后的弹幕总数（按时间升序，上限 5000 条）。
    pub total: usize,
    /// 弹幕条目列表。
    pub items: Vec<DanmakuItem>,
}

/// 根据音频文件路径查找同目录同名的 `.danmaku.xml` 弹幕伴随文件。
pub fn find_song_danmaku_path(song_path: &Path) -> Option<PathBuf> {
    let parent = song_path.parent()?;
    let stem = song_path.file_stem()?.to_string_lossy();
    let preferred = parent.join(format!("{stem}.danmaku.xml"));
    if preferred.is_file() {
        return Some(preferred);
    }
    let alt = parent.join(format!("{stem}.xml"));
    if alt.is_file() {
        return Some(alt);
    }
    None
}

/// 根据音频文件路径查找同目录同名的 MV 视频伴随文件（`.mv.mp4` / `.mv.webm` / `.mv.mkv` / `.mp4`）。
pub fn find_song_mv_path(song_path: &Path) -> Option<PathBuf> {
    let parent = song_path.parent()?;
    let stem = song_path.file_stem()?.to_string_lossy();
    for suffix in [".mv.mp4", ".mv.webm", ".mv.mkv", ".mp4"] {
        let candidate = parent.join(format!("{stem}{suffix}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// 解析 B 站标准 XML 弹幕文件（`<d p="time,mode,size,color,...">text</d>`）。
///
/// 最多保留 5000 条并按时间升序排列，避免超大弹幕文件拖慢浏览器渲染。
pub fn parse_bilibili_danmaku_xml(raw: &str) -> Vec<DanmakuItem> {
    const MAX_ITEMS: usize = 5000;
    let mut reader = Reader::from_str(raw);
    reader.config_mut().trim_text(true);

    let mut items = Vec::new();
    let mut current_meta: Option<(f64, u8, u8, String)> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if e.name().as_ref() == "d" => {
                current_meta = e.attributes().flatten().find_map(|attr| {
                    if attr.key.as_ref() != "p" {
                        return None;
                    }
                    let val = attr.normalized_value(XmlVersion::default()).ok()?;
                    parse_danmaku_p_attr(&val)
                });
            }
            Ok(Event::Text(e)) => {
                if let Some((time, mode, size, color)) = current_meta.take() {
                    let text = e.xml_content(XmlVersion::default());
                    let cleaned = text.trim();
                    if !cleaned.is_empty() {
                        items.push(DanmakuItem {
                            time,
                            mode,
                            size,
                            color,
                            text: cleaned.to_string(),
                        });
                    }
                }
            }
            Ok(Event::CData(e)) => {
                if let Some((time, mode, size, color)) = current_meta.take() {
                    let cleaned = e.as_ref().trim();
                    if !cleaned.is_empty() {
                        items.push(DanmakuItem {
                            time,
                            mode,
                            size,
                            color,
                            text: cleaned.to_string(),
                        });
                    }
                }
            }
            Ok(Event::End(e)) if e.name().as_ref() == "d" => {
                current_meta = None;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }

    items.sort_by(|a, b| a.time.total_cmp(&b.time));
    if items.len() > MAX_ITEMS {
        // 均匀抽样保留全曲时间分布
        let step = items.len() as f64 / MAX_ITEMS as f64;
        let mut sampled = Vec::with_capacity(MAX_ITEMS);
        for i in 0..MAX_ITEMS {
            let idx = ((i as f64) * step).floor() as usize;
            if let Some(item) = items.get(idx) {
                sampled.push(item.clone());
            }
        }
        return sampled;
    }
    items
}

fn parse_danmaku_p_attr(p: &str) -> Option<(f64, u8, u8, String)> {
    let mut parts = p.split(',');
    let time: f64 = parts.next()?.trim().parse().ok()?;
    if !time.is_finite() || time < 0.0 {
        return None;
    }
    let mode: u8 = parts
        .next()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(1);
    let size: u8 = parts
        .next()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(25);
    let color_int: u32 = parts
        .next()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0x00FF_FFFF);
    let color = format!("#{:06X}", color_int & 0x00FF_FFFF);
    Some((time, mode, size, color))
}

/// 将常见视频字幕（SRT / WebVTT / B站 BCC JSON / YouTube JSON3）转换为标准 `[mm:ss.xx]` LRC 歌词。
pub fn subtitle_to_lrc(raw: &str, ext: &str) -> Option<String> {
    let ext_lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let mut cues: Vec<(f64, String)> =
        if ext_lower == "json" || ext_lower == "json3" || raw.trim_start().starts_with('{') {
            parse_json_subtitles(raw)
        } else {
            parse_srt_or_vtt_subtitles(raw)
        };

    cues.retain(|(t, text)| t.is_finite() && *t >= 0.0 && !text.trim().is_empty());
    if cues.is_empty() {
        return None;
    }
    cues.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut lines = Vec::with_capacity(cues.len());
    let mut prev_text = String::new();
    let mut prev_time = -1.0_f64;
    for (time, text) in cues {
        let cleaned = clean_subtitle_line(&text);
        if cleaned.is_empty() {
            continue;
        }
        if cleaned == prev_text && (time - prev_time).abs() < 0.25 {
            continue;
        }
        lines.push(format!("{}{}", format_lrc_timestamp(time), cleaned));
        prev_text = cleaned;
        prev_time = time;
    }

    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

fn format_lrc_timestamp(seconds: f64) -> String {
    let total_cs = (seconds.max(0.0) * 100.0).round() as u64;
    let minutes = total_cs / 6000;
    let secs = (total_cs % 6000) / 100;
    let cs = total_cs % 100;
    format!("[{minutes:02}:{secs:02}.{cs:02}]")
}

fn clean_subtitle_line(raw: &str) -> String {
    // 移除简单 HTML/VTT/ASS 样式标签（如 <i>、</c>、{\an8}）
    let mut out = String::with_capacity(raw.len());
    let mut in_angle = false;
    let mut in_brace = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_angle = true,
            '>' if in_angle => in_angle = false,
            '{' => in_brace = true,
            '}' if in_brace => in_brace = false,
            '\r' | '\n' => {
                if !in_angle && !in_brace {
                    out.push(' ');
                }
            }
            _ if !in_angle && !in_brace => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_timestamp_seconds(raw: &str) -> Option<f64> {
    let clean = raw.split_whitespace().next()?.replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => {
            let hours: f64 = h.parse().ok()?;
            let mins: f64 = m.parse().ok()?;
            let secs: f64 = s.parse().ok()?;
            Some(hours * 3600.0 + mins * 60.0 + secs)
        }
        [m, s] => {
            let mins: f64 = m.parse().ok()?;
            let secs: f64 = s.parse().ok()?;
            Some(mins * 60.0 + secs)
        }
        _ => None,
    }
}

fn parse_srt_or_vtt_subtitles(raw: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let Some(arrow_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let timing_line = lines[arrow_idx];
        let Some((start_raw, _)) = timing_line.split_once("-->") else {
            continue;
        };
        let Some(start_secs) = parse_timestamp_seconds(start_raw) else {
            continue;
        };
        let text_lines = &lines[arrow_idx + 1..];
        if text_lines.is_empty() {
            continue;
        }
        let text = text_lines.join(" / ");
        out.push((start_secs, text));
    }
    out
}

fn parse_json_subtitles(raw: &str) -> Vec<(f64, String)> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    // 1. B站 BCC 字幕格式：{"body": [{"from": 1.23, "to": 3.45, "content": "..."}]}
    if let Some(body) = val.get("body").and_then(|v| v.as_array()) {
        for item in body {
            if let (Some(from), Some(content)) = (
                item.get("from").and_then(|v| v.as_f64()),
                item.get("content").and_then(|v| v.as_str()),
            ) {
                out.push((from, content.to_string()));
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    // 2. YouTube JSON3 字幕格式：{"events": [{"tStartMs": 1230, "segs": [{"utf8": "..."}]}]}
    if let Some(events) = val.get("events").and_then(|v| v.as_array()) {
        for ev in events {
            let Some(start_ms) = ev.get("tStartMs").and_then(|v| v.as_f64()) else {
                continue;
            };
            let Some(segs) = ev.get("segs").and_then(|v| v.as_array()) else {
                continue;
            };
            let text: String = segs
                .iter()
                .filter_map(|s| s.get("utf8").and_then(|u| u.as_str()))
                .collect();
            if !text.trim().is_empty() {
                out.push((start_ms / 1000.0, text));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_srt_vtt_bcc_and_json3_subtitles_to_lrc() {
        let srt = "1\n00:00:05,250 --> 00:00:08,000\n<i>故事的小黄花</i>\n\n2\n00:01:02,500 --> 00:01:06,000\n从出生那年就飘着\n";
        let lrc = subtitle_to_lrc(srt, "srt").unwrap();
        assert_eq!(lrc, "[00:05.25]故事的小黄花\n[01:02.50]从出生那年就飘着");

        let vtt = "WEBVTT\n\n00:12.340 --> 00:15.000 align:center\n<c>Hello World</c>\n";
        assert_eq!(
            subtitle_to_lrc(vtt, "vtt").unwrap(),
            "[00:12.34]Hello World"
        );

        let bcc = r#"{"body":[{"from":1.5,"to":4.0,"content":"开口跪"},{"from":10.2,"to":14.0,"content":"神回"}]}"#;
        assert_eq!(
            subtitle_to_lrc(bcc, "json").unwrap(),
            "[00:01.50]开口跪\n[00:10.20]神回"
        );

        let json3 = r#"{"events":[{"tStartMs":2350,"segs":[{"utf8":"First "},{"utf8":"Line"}]}]}"#;
        assert_eq!(
            subtitle_to_lrc(json3, "json3").unwrap(),
            "[00:02.35]First Line"
        );
    }

    #[test]
    fn parses_bilibili_danmaku_xml_and_sorts_by_time() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><i>
            <d p="12.5,5,25,16711680,1700000000,0,abc,1">高能预警</d>
            <d p="3.2,1,25,16777215,1700000000,0,def,2">开口跪！！</d>
        </i>"#;
        let items = parse_bilibili_danmaku_xml(xml);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "开口跪！！");
        assert_eq!(items[0].mode, 1);
        assert_eq!(items[0].color, "#FFFFFF");
        assert_eq!(items[1].text, "高能预警");
        assert_eq!(items[1].mode, 5);
        assert_eq!(items[1].color, "#FF0000");
    }
}
