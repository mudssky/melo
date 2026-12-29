use crate::core::model::track_content::LyricLine;

pub mod lrclib;
pub mod provider;

/// LRC 元数据标签名（不参与时间轴）。
const LRC_METADATA_TAGS: &[&str] = &[
    "ti", "ar", "al", "by", "offset", "length", "re", "ve", "tool", "id",
];

/// 判断歌词文本是否包含标准 LRC 时间标签（`[mm:ss.xx]`）。
///
/// # 参数
/// - `raw`：原始歌词文本
///
/// # 返回值
/// - `bool`：存在至少一条有效 LRC 时间戳时为 `true`
pub fn has_lrc_timestamps(raw: &str) -> bool {
    raw.lines()
        .any(|line| !extract_lrc_timestamps(line.trim()).0.is_empty())
}

/// 将原始歌词文本解析为可按时间轴消费的歌词行。
///
/// 支持：
/// - 标准 `[mm:ss.xx]` / `[mm:ss.xxx]` 时间标签
/// - 同一行多个时间戳
/// - `[offset:±毫秒]` 全局偏移
/// - 双语同时间戳（两行成对，各自保留）
/// - 无时间戳时回退为按行号伪时间轴
///
/// # 参数
/// - `raw`：原始歌词文本，支持 LRC 与纯文本
///
/// # 返回值
/// - `Vec<LyricLine>`：按时间顺序排列的歌词行列表
pub fn parse_lyrics_timeline(raw: &str) -> Vec<LyricLine> {
    let offset_seconds = parse_lrc_offset_seconds(raw);
    let mut timed = Vec::new();
    let mut plain_fallback = Vec::new();

    for (plain_index, raw_line) in raw.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        let (timestamps, text) = extract_lrc_timestamps(line);
        if timestamps.is_empty() {
            // 纯元数据行（如 [ti:...]）不进入 plain 回退。
            if is_metadata_only_line(line) {
                continue;
            }
            plain_fallback.push(LyricLine {
                timestamp_seconds: plain_index as f64,
                text: line.to_string(),
            });
            continue;
        }

        let content = text.trim();
        // 空文本时间戳行（常见于 LRC 段落间隔）跳过，避免污染高亮。
        if content.is_empty() {
            continue;
        }

        for timestamp in timestamps {
            timed.push(LyricLine {
                timestamp_seconds: (timestamp + offset_seconds).max(0.0),
                text: content.to_string(),
            });
        }
    }

    if timed.is_empty() {
        return plain_fallback;
    }

    timed.sort_by(|left, right| {
        left.timestamp_seconds
            .partial_cmp(&right.timestamp_seconds)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    timed
}

/// 从原始歌词中提取纯文本（去掉 LRC 时间戳与元数据标签）。
///
/// # 参数
/// - `raw`：原始歌词文本
///
/// # 返回值
/// - `String`：适合展示的纯文本歌词
pub fn plain_lyrics_from_raw(raw: &str) -> String {
    raw.lines()
        .filter_map(|raw_line| {
            let line = raw_line.trim();
            if line.is_empty() || is_metadata_only_line(line) {
                return None;
            }
            let (_timestamps, text) = extract_lrc_timestamps(line);
            let content = text.trim();
            if content.is_empty() {
                None
            } else {
                Some(content.to_string())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 将时间轴序列化为 JSON 字符串。
///
/// # 参数
/// - `lines`：时间轴歌词
///
/// # 返回值
/// - `MeloResult<String>`：JSON 文本
pub fn timed_lines_to_json(lines: &[LyricLine]) -> Result<String, serde_json::Error> {
    serde_json::to_string(lines)
}

/// 从 JSON 反序列化时间轴。
///
/// # 参数
/// - `json`：`timed_lines_json` 列内容
///
/// # 返回值
/// - `Option<Vec<LyricLine>>`：解析成功时返回时间轴
pub fn timed_lines_from_json(json: &str) -> Option<Vec<LyricLine>> {
    serde_json::from_str(json).ok()
}

/// 根据原始歌词与可选缓存构建时间轴。
///
/// # 参数
/// - `raw`：原始歌词
/// - `timed_lines_json`：可选缓存
///
/// # 返回值
/// - `Vec<LyricLine>`：最终时间轴
pub fn resolve_timed_lines(raw: Option<&str>, timed_lines_json: Option<&str>) -> Vec<LyricLine> {
    if let Some(json) = timed_lines_json
        && let Some(lines) = timed_lines_from_json(json)
        && !lines.is_empty()
    {
        return lines;
    }

    raw.map(parse_lyrics_timeline).unwrap_or_default()
}

/// 解析 LRC 全局 offset（毫秒 → 秒）。
///
/// # 参数
/// - `raw`：原始歌词
///
/// # 返回值
/// - `f64`：偏移秒数；未声明时为 0
fn parse_lrc_offset_seconds(raw: &str) -> f64 {
    for raw_line in raw.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some(end) = rest.find(']') else {
            continue;
        };
        let tag = &rest[..end];
        let Some((name, value)) = tag.split_once(':') else {
            continue;
        };
        if !name.eq_ignore_ascii_case("offset") {
            continue;
        }
        let millis = value.trim().parse::<f64>().unwrap_or(0.0);
        return millis / 1000.0;
    }
    0.0
}

/// 提取一行中的全部时间戳与正文。
///
/// # 参数
/// - `line`：单行歌词
///
/// # 返回值
/// - `(Vec<f64>, String)`：时间戳秒数列表与剩余文本
fn extract_lrc_timestamps(line: &str) -> (Vec<f64>, String) {
    let mut timestamps = Vec::new();
    let mut cursor = line;

    while let Some(rest) = cursor.strip_prefix('[') {
        let Some(end) = rest.find(']') else {
            break;
        };
        let tag = &rest[..end];
        let after = &rest[end + 1..];

        if let Some(seconds) = parse_timestamp_tag(tag) {
            timestamps.push(seconds);
            cursor = after;
            continue;
        }

        // 非时间戳标签：若尚未读到时间戳，整行可能是元数据；否则停止扫描。
        if timestamps.is_empty() {
            return (Vec::new(), line.to_string());
        }
        break;
    }

    if timestamps.is_empty() {
        (Vec::new(), line.to_string())
    } else {
        (timestamps, cursor.to_string())
    }
}

/// 解析单个时间戳标签。
///
/// # 参数
/// - `tag`：方括号内文本
///
/// # 返回值
/// - `Option<f64>`：成功时返回秒数
fn parse_timestamp_tag(tag: &str) -> Option<f64> {
    let (minutes_text, seconds_text) = tag.split_once(':')?;
    // 元数据标签（ti/ar/...）不是时间戳。
    if minutes_text.chars().any(|ch| ch.is_ascii_alphabetic()) {
        return None;
    }
    let minutes = minutes_text.parse::<f64>().ok()?;
    let seconds = seconds_text.parse::<f64>().ok()?;
    Some(minutes * 60.0 + seconds)
}

/// 判断是否为仅含元数据标签的行。
///
/// # 参数
/// - `line`：单行歌词
///
/// # 返回值
/// - `bool`：是否为元数据行
fn is_metadata_only_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('[') else {
        return false;
    };
    let Some(end) = rest.find(']') else {
        return false;
    };
    let tag = &rest[..end];
    let Some((name, _)) = tag.split_once(':') else {
        return false;
    };
    LRC_METADATA_TAGS
        .iter()
        .any(|item| item.eq_ignore_ascii_case(name))
        && parse_timestamp_tag(tag).is_none()
}

#[cfg(test)]
mod tests;
