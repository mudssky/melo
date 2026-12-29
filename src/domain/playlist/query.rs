use crate::core::error::{MeloError, MeloResult};

/// Smart playlist 与库搜索共用的查询对象。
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

impl SmartQuery {
    /// 将用户输入的查询字符串解析成结构化查询。
    ///
    /// 支持字段语法：
    /// - `artist:` / `album:` / `genre:` / `year:2020..2025`
    /// - `favorite:true` / `fav:true`
    /// - `rating>=4.5` / `rating<=3.5` / `rating:4` / `rating:3.5..5`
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
                let mut parts = value.splitn(2, "..");
                query.year_start = parts.next().and_then(|part| part.parse::<i32>().ok());
                query.year_end = parts.next().and_then(|part| part.parse::<i32>().ok());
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
            } else {
                query.free_text.push(token);
            }
        }

        Ok(query)
    }
}
