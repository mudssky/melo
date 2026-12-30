use crate::core::error::{MeloError, MeloResult};

/// Smart playlist、曲库搜索与 CLI `melo library ls / modify` 共用的结构化查询对象。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SmartQuery {
    /// 艺术家过滤。
    pub artist: Option<String>,
    /// 专辑过滤。
    pub album: Option<String>,
    /// 流派过滤。
    pub genre: Option<String>,
    /// 起始年份。
    pub year_start: Option<i32>,
    /// 结束年份。
    pub year_end: Option<i32>,
    /// 喜欢筛选（`Some(true)` 仅看红心收藏）。
    pub favorite: Option<bool>,
    /// 最低半星评分（`0..=10`，如 `8` 表示 `>= 4.0★`、`9` 表示 `>= 4.5★`）。
    pub min_rating: Option<u8>,
    /// 最高半星评分（`0..=10`）。
    pub max_rating: Option<u8>,
    /// 最低 BPM（含边界）。
    pub min_bpm: Option<u32>,
    /// 最高 BPM（含边界）。
    pub max_bpm: Option<u32>,
    /// 语言筛选（`lang:` / `language:`）。
    pub language: Option<String>,
    /// 主内容分组筛选（`grouping:`）。
    pub grouping: Option<String>,
    /// 音频格式筛选（`format:`，如 `flac` / `mp3`）。
    pub format: Option<String>,
    /// 所在目录/相对路径筛选（`dir:` / `path:`）。
    pub dir: Option<String>,
    /// 作曲筛选（`composer:`）。
    pub composer: Option<String>,
    /// 作词筛选（`lyricist:`）。
    pub lyricist: Option<String>,
    /// 编曲筛选（`arranger:`）。
    pub arranger: Option<String>,
    /// 备注筛选（`comment:`）。
    pub comment: Option<String>,
    /// 必须包含的自定义标签列表（`tag:`，支持层级前缀匹配，如 `tag:Vtuber` 命中 `Vtuber` 及 `Vtuber/*`）。
    pub include_tags: Vec<String>,
    /// 必须排除的自定义标签列表（`-tag:`，支持层级前缀排除）。
    pub exclude_tags: Vec<String>,
    /// 自定义 KV 字段过滤列表（`field.<key>:<value>`）。
    pub custom_fields: Vec<(String, String)>,
    /// 显式歌词正文检索词列表（`lyrics:` / `lrc:`，支持多词叠加匹配）。
    pub lyrics: Vec<String>,
    /// 自由文本词项。
    pub free_text: Vec<String>,
}

/// 将星级字符串（如 `"4"`、`"4.5"`、`"0.5"`）解析为半星刻度整数（`0..=10`）。
fn parse_stars_to_half_stars(raw: &str) -> Option<u8> {
    let v = raw.trim().parse::<f64>().ok()?;
    if !v.is_finite() || !(0.0..=5.0).contains(&v) {
        return None;
    }
    let half = (v * 2.0).round();
    u8::try_from(half as i64).ok().filter(|&n| n <= 10)
}

fn parse_bool_flag(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "y" => Some(true),
        "false" | "0" | "no" | "n" => Some(false),
        _ => None,
    }
}

fn parse_bpm_value(raw: &str) -> Option<u32> {
    raw.trim()
        .parse::<u32>()
        .ok()
        .filter(|&v| v > 0 && v <= 1000)
}

impl SmartQuery {
    /// 将用户输入的查询字符串解析成结构化查询。
    ///
    /// 支持字段语法：
    /// - `artist:` / `album:` / `genre:` / `year:2020..2025` / `year:2020`
    /// - `favorite:true` / `fav:true`
    /// - `rating>=4.5` / `rating<=3.5` / `rating:4` / `rating:3.5..5`
    /// - `bpm>=130` / `bpm<=100` / `bpm:120..160` / `bpm:140`
    /// - `lang:` / `language:` / `grouping:` / `format:` / `dir:` / `path:`
    /// - `composer:` / `lyricist:` / `arranger:` / `comment:`
    /// - `tag:Vtuber` / `-tag:伴奏`（层级前缀匹配）
    /// - `field.<key>:<value>`（自定义 KV 灵活字段筛选）
    /// - `lyrics:<关键词>` / `lrc:<关键词>`（仅检索歌词纯文本，支持多次叠加）
    ///
    /// # 参数
    /// - `input`：原始查询字符串
    ///
    /// # 返回值
    /// - `MeloResult<Self>`：解析后的结构化查询
    pub fn parse(input: &str) -> MeloResult<Self> {
        let mut query = Self::default();

        for token in shell_words::split(input).map_err(|err| MeloError::Message(err.to_string()))? {
            if let Some(value) = token.strip_prefix("artist:") {
                query.artist = Some(value.to_string());
            } else if let Some(value) = token.strip_prefix("album:") {
                query.album = Some(value.to_string());
            } else if let Some(value) = token.strip_prefix("genre:") {
                query.genre = Some(value.to_string());
            } else if let Some(value) = token.strip_prefix("year:") {
                if let Some((start_raw, end_raw)) = value.split_once("..") {
                    query.year_start = start_raw.parse::<i32>().ok();
                    query.year_end = end_raw.parse::<i32>().ok();
                } else if let Ok(exact) = value.parse::<i32>() {
                    query.year_start = Some(exact);
                    query.year_end = Some(exact);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token
                .strip_prefix("favorite:")
                .or_else(|| token.strip_prefix("fav:"))
            {
                if let Some(flag) = parse_bool_flag(value) {
                    query.favorite = Some(flag);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token.strip_prefix("rating>=") {
                if let Some(half) = parse_stars_to_half_stars(value) {
                    query.min_rating = Some(half);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token.strip_prefix("rating<=") {
                if let Some(half) = parse_stars_to_half_stars(value) {
                    query.max_rating = Some(half);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token.strip_prefix("rating:") {
                if let Some((start_raw, end_raw)) = value.split_once("..") {
                    let start = if start_raw.is_empty() {
                        None
                    } else {
                        parse_stars_to_half_stars(start_raw)
                    };
                    let end = if end_raw.is_empty() {
                        None
                    } else {
                        parse_stars_to_half_stars(end_raw)
                    };
                    if start.is_some() || end.is_some() {
                        query.min_rating = start;
                        query.max_rating = end;
                    } else {
                        query.free_text.push(token);
                    }
                } else if let Some(exact) = parse_stars_to_half_stars(value) {
                    query.min_rating = Some(exact);
                    query.max_rating = Some(exact);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token.strip_prefix("bpm>=") {
                if let Some(bpm) = parse_bpm_value(value) {
                    query.min_bpm = Some(bpm);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token.strip_prefix("bpm<=") {
                if let Some(bpm) = parse_bpm_value(value) {
                    query.max_bpm = Some(bpm);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token.strip_prefix("bpm:") {
                if let Some((start_raw, end_raw)) = value.split_once("..") {
                    let start = if start_raw.is_empty() {
                        None
                    } else {
                        parse_bpm_value(start_raw)
                    };
                    let end = if end_raw.is_empty() {
                        None
                    } else {
                        parse_bpm_value(end_raw)
                    };
                    if start.is_some() || end.is_some() {
                        query.min_bpm = start;
                        query.max_bpm = end;
                    } else {
                        query.free_text.push(token);
                    }
                } else if let Some(exact) = parse_bpm_value(value) {
                    query.min_bpm = Some(exact);
                    query.max_bpm = Some(exact);
                } else {
                    query.free_text.push(token);
                }
            } else if let Some(value) = token
                .strip_prefix("lang:")
                .or_else(|| token.strip_prefix("language:"))
            {
                if !value.trim().is_empty() {
                    query.language = Some(value.trim().to_string());
                }
            } else if let Some(value) = token.strip_prefix("grouping:") {
                if !value.trim().is_empty() {
                    query.grouping = Some(value.trim().to_string());
                }
            } else if let Some(value) = token.strip_prefix("format:") {
                if !value.trim().is_empty() {
                    query.format = Some(value.trim().to_ascii_lowercase());
                }
            } else if let Some(value) = token
                .strip_prefix("dir:")
                .or_else(|| token.strip_prefix("path:"))
            {
                if !value.trim().is_empty() {
                    query.dir = Some(value.trim().to_string());
                }
            } else if let Some(value) = token.strip_prefix("composer:") {
                if !value.trim().is_empty() {
                    query.composer = Some(value.trim().to_string());
                }
            } else if let Some(value) = token.strip_prefix("lyricist:") {
                if !value.trim().is_empty() {
                    query.lyricist = Some(value.trim().to_string());
                }
            } else if let Some(value) = token.strip_prefix("arranger:") {
                if !value.trim().is_empty() {
                    query.arranger = Some(value.trim().to_string());
                }
            } else if let Some(value) = token.strip_prefix("comment:") {
                if !value.trim().is_empty() {
                    query.comment = Some(value.trim().to_string());
                }
            } else if let Some(value) = token
                .strip_prefix("lyrics:")
                .or_else(|| token.strip_prefix("lrc:"))
            {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    query.lyrics.push(trimmed.to_string());
                }
            } else if let Some(value) = token
                .strip_prefix("-tag:")
                .or_else(|| token.strip_prefix("-tags:"))
            {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    query.exclude_tags.push(trimmed.to_string());
                }
            } else if let Some(value) = token
                .strip_prefix("tag:")
                .or_else(|| token.strip_prefix("tags:"))
            {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    query.include_tags.push(trimmed.to_string());
                }
            } else if let Some(rest) = token.strip_prefix("field.") {
                if let Some((k, v)) = rest.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().to_string();
                    if !key.is_empty() && !val.is_empty() {
                        query.custom_fields.push((key, val));
                    } else {
                        query.free_text.push(token);
                    }
                } else {
                    query.free_text.push(token);
                }
            } else {
                query.free_text.push(token);
            }
        }

        Ok(query)
    }
}
