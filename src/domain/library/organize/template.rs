//! 曲库路径整理预设清单、模板语法解析、跨平台路径清洗与相对路径渲染。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::core::error::{MeloError, MeloResult};

use super::types::{OrganizePresetsResponse, OrganizeTemplatePreset, OrganizeTemplateVariable};

/// 单段文件名/目录名的 UTF-8 安全最大字节数（预留空间给扩展名与冲突后缀 ` (2)`）。
pub(super) const MAX_SEGMENT_BYTES: usize = 180;

/// Windows 跨平台保留设备文件名（不区分大小写）。
const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// 返回内置预设模板与可用变量说明，供 API/CLI/Web UI 共享单一真源。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `OrganizePresetsResponse`：预设模板与变量目录
pub fn list_organize_presets() -> OrganizePresetsResponse {
    OrganizePresetsResponse {
        presets: vec![
            OrganizeTemplatePreset {
                id: "album_classic".to_string(),
                label: "经典专辑目录".to_string(),
                template: "{{album_artist}}/{{album}}/{{track_number}} - {{title}}".to_string(),
                description:
                    "按专辑艺人 / 专辑分目录，文件名带两位数曲目号，无曲目号时自动折叠分隔符。"
                        .to_string(),
            },
            OrganizeTemplatePreset {
                id: "keep_top_dir".to_string(),
                label: "保留顶层分类目录".to_string(),
                template: "{{top_dir}}/{{title}} - {{artist}}".to_string(),
                description: "保留现有顶层目录（如 AnimeSongs/、Vtuber/），统一规整内部文件名。"
                    .to_string(),
            },
            OrganizeTemplatePreset {
                id: "artist_album".to_string(),
                label: "艺人 / 专辑 / 歌名".to_string(),
                template: "{{artist}}/{{album}}/{{title}}".to_string(),
                description: "简洁三级目录结构，不含曲目号前缀。".to_string(),
            },
            OrganizeTemplatePreset {
                id: "artist_flat".to_string(),
                label: "按艺人平铺".to_string(),
                template: "{{artist}}/{{title}}".to_string(),
                description: "适合单曲为主的曲库，每位艺人一个文件夹。".to_string(),
            },
            OrganizeTemplatePreset {
                id: "flat_title_artist".to_string(),
                label: "单层 歌名 - 艺人".to_string(),
                template: "{{title}} - {{artist}}".to_string(),
                description: "单层平铺命名，适合车载 U 盘或临时精选目录。".to_string(),
            },
            OrganizeTemplatePreset {
                id: "grouping_hierarchy".to_string(),
                label: "按主分类 Grouping 归档".to_string(),
                template: "{{grouping}}/{{title}} - {{artist}}".to_string(),
                description: "按音频标准 Grouping 字段（支持多级如 Vtuber/AZKi）确定唯一物理目录。"
                    .to_string(),
            },
            OrganizeTemplatePreset {
                id: "playlist_group".to_string(),
                label: "按主歌单归类".to_string(),
                template: "{{playlist}}/{{title}} - {{artist}}".to_string(),
                description: "按歌曲归属的主歌单名建立一级目录，无歌单时归入 Unassigned。"
                    .to_string(),
            },
        ],
        variables: vec![
            OrganizeTemplateVariable {
                name: "album_artist".to_string(),
                token: "{{album_artist}}".to_string(),
                description: "专辑艺人（缺失时自动回退至 artist，再回退 Unknown Artist）"
                    .to_string(),
                example: "周杰伦".to_string(),
            },
            OrganizeTemplateVariable {
                name: "artist".to_string(),
                token: "{{artist}}".to_string(),
                description: "曲目艺人（缺失时回退 Unknown Artist）".to_string(),
                example: "AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "album".to_string(),
                token: "{{album}}".to_string(),
                description: "专辑名（缺失时回退 Unknown Album）".to_string(),
                example: "叶惠美".to_string(),
            },
            OrganizeTemplateVariable {
                name: "title".to_string(),
                token: "{{title}}".to_string(),
                description: "曲目标题（缺失时回退原文件名主干）".to_string(),
                example: "晴天".to_string(),
            },
            OrganizeTemplateVariable {
                name: "track_number".to_string(),
                token: "{{track_number}}".to_string(),
                description:
                    "曲目号（默认 2 位补零，可写 {{track_number:3}}；缺失时自动折叠相邻分隔符）"
                        .to_string(),
                example: "01".to_string(),
            },
            OrganizeTemplateVariable {
                name: "disc_number".to_string(),
                token: "{{disc_number}}".to_string(),
                description: "碟片号（可选写 {{disc_number:2}}；缺失时自动折叠相邻分隔符）"
                    .to_string(),
                example: "1".to_string(),
            },
            OrganizeTemplateVariable {
                name: "year".to_string(),
                token: "{{year}}".to_string(),
                description: "发行年份（缺失时自动折叠相邻分隔符）".to_string(),
                example: "2003".to_string(),
            },
            OrganizeTemplateVariable {
                name: "genre".to_string(),
                token: "{{genre}}".to_string(),
                description: "音乐流派（缺失时回退 Unknown Genre）".to_string(),
                example: "Electronic".to_string(),
            },
            OrganizeTemplateVariable {
                name: "format".to_string(),
                token: "{{format}}".to_string(),
                description: "音频格式小写（如 flac / mp3 / m4a）".to_string(),
                example: "flac".to_string(),
            },
            OrganizeTemplateVariable {
                name: "top_dir".to_string(),
                token: "{{top_dir}}".to_string(),
                description: "保留歌曲在所属根目录下的现有顶层目录（根目录直放时为空）".to_string(),
                example: "AnimeSongs".to_string(),
            },
            OrganizeTemplateVariable {
                name: "parent_dir".to_string(),
                token: "{{parent_dir}}".to_string(),
                description: "保留歌曲当前的父目录相对路径（支持多级目录）".to_string(),
                example: "Vtuber/AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "playlist".to_string(),
                token: "{{playlist}}".to_string(),
                description: "歌曲归属的主歌单名（多歌单取首个，无歌单回退 Unassigned）"
                    .to_string(),
                example: "AnimeSongs".to_string(),
            },
            OrganizeTemplateVariable {
                name: "grouping".to_string(),
                token: "{{grouping}}".to_string(),
                description: "主内容分组（标准 Grouping 帧，支持多级目录如 Vtuber/AZKi）"
                    .to_string(),
                example: "Vtuber/AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "language".to_string(),
                token: "{{language}}".to_string(),
                description: "歌词/音频语言（如 jp / zh / en；缺失时自动折叠分隔符）".to_string(),
                example: "jp".to_string(),
            },
            OrganizeTemplateVariable {
                name: "bpm".to_string(),
                token: "{{bpm}}".to_string(),
                description: "BPM 节拍速度（缺失时自动折叠分隔符）".to_string(),
                example: "158".to_string(),
            },
            OrganizeTemplateVariable {
                name: "tag".to_string(),
                token: "{{tag}}".to_string(),
                description: "歌曲首个自定义标签（支持多级如 Vtuber/AZKi，无标签时省略）"
                    .to_string(),
                example: "Vtuber/AZKi".to_string(),
            },
            OrganizeTemplateVariable {
                name: "field.<key>".to_string(),
                token: "{{field.vtubername}}".to_string(),
                description: "引用任意自定义 KV 灵活字段（将 vtubername 替换为实际键名）"
                    .to_string(),
                example: "AZKi".to_string(),
            },
        ],
    }
}

/// 模板变量枚举。
#[derive(Debug, Clone, PartialEq, Eq)]
enum TemplateVar {
    Artist,
    AlbumArtist,
    Album,
    Title,
    TrackNumber,
    DiscNumber,
    Year,
    Genre,
    Format,
    TopDir,
    ParentDir,
    Playlist,
    Grouping,
    Language,
    Bpm,
    Tag,
    CustomField(String),
}

impl TemplateVar {
    fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        if let Some(key) = lower.strip_prefix("field.") {
            let trimmed = key.trim();
            if !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Some(Self::CustomField(trimmed.to_string()));
            }
            return None;
        }
        match lower.as_str() {
            "artist" => Some(Self::Artist),
            "album_artist" | "albumartist" => Some(Self::AlbumArtist),
            "album" => Some(Self::Album),
            "title" => Some(Self::Title),
            "track_number" | "track" | "track_no" => Some(Self::TrackNumber),
            "disc_number" | "disc" | "disc_no" => Some(Self::DiscNumber),
            "year" => Some(Self::Year),
            "genre" => Some(Self::Genre),
            "format" => Some(Self::Format),
            "top_dir" => Some(Self::TopDir),
            "parent_dir" => Some(Self::ParentDir),
            "playlist" => Some(Self::Playlist),
            "grouping" => Some(Self::Grouping),
            "language" | "lang" => Some(Self::Language),
            "bpm" => Some(Self::Bpm),
            "tag" => Some(Self::Tag),
            _ => None,
        }
    }

    fn is_optional_collapsible(&self) -> bool {
        matches!(
            self,
            Self::TrackNumber
                | Self::DiscNumber
                | Self::Year
                | Self::Bpm
                | Self::Language
                | Self::TopDir
                | Self::ParentDir
                | Self::Grouping
                | Self::Tag
                | Self::CustomField(_)
        )
    }
}

/// 单个路径段内的模板片段。
#[derive(Debug, Clone, PartialEq, Eq)]
enum SegmentPart {
    Literal(String),
    Var {
        var: TemplateVar,
        width: Option<usize>,
    },
}

/// 解析完成后的路径模板（按 `/` 切分为有序段列表）。
#[derive(Debug, Clone)]
pub struct ParsedTemplate {
    /// 规范化后的原始模板文本。
    pub normalized: String,
    segments: Vec<Vec<SegmentPart>>,
}

/// 渲染模板所需的单曲上下文。
#[derive(Debug, Clone, Default)]
pub struct OrganizeTemplateContext {
    /// 曲目标题。
    pub title: String,
    /// 原音频文件名主干（兜底用）。
    pub original_stem: String,
    /// 艺人名。
    pub artist: Option<String>,
    /// 专辑艺人名。
    pub album_artist: Option<String>,
    /// 专辑名。
    pub album: Option<String>,
    /// 曲目号。
    pub track_no: Option<i64>,
    /// 碟片号。
    pub disc_no: Option<i64>,
    /// 发行年份。
    pub year: Option<i64>,
    /// 流派。
    pub genre: Option<String>,
    /// 音频扩展名（小写，不含 `.`）。
    pub format: String,
    /// 相对所属根目录的当前顶层目录。
    pub top_dir: Option<String>,
    /// 相对所属根目录的当前父目录路径（POSIX `/`）。
    pub parent_dir: Option<String>,
    /// 歌曲归属的主歌单名。
    pub playlist: Option<String>,
    /// 主内容分组（支持多级 `/` 路径，如 `Vtuber/AZKi`）。
    pub grouping: Option<String>,
    /// 歌词/音频语言。
    pub language: Option<String>,
    /// BPM 节拍速度。
    pub bpm: Option<i64>,
    /// 歌曲首个自定义标签（支持多级 `/` 路径）。
    pub primary_tag: Option<String>,
    /// 自定义 KV 灵活字段映射。
    pub custom_fields: BTreeMap<String, String>,
}

/// 渲染完成后的相对路径结果（已通过跨平台清洗与安全校验）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedRelativePath {
    /// 相对目录各段（不含文件名）。
    pub dirs: Vec<String>,
    /// 清洗后的文件名主干（不含扩展名）。
    pub file_stem: String,
    /// 保留的原文件扩展名（不含 `.`）。
    pub extension: String,
}

impl RenderedRelativePath {
    /// 拼接目标根目录得到绝对路径。
    pub fn to_target_path(&self, root: &Path, stem_override: Option<&str>) -> PathBuf {
        let mut out = root.to_path_buf();
        for dir in &self.dirs {
            out.push(dir);
        }
        let stem = stem_override.unwrap_or(&self.file_stem);
        if self.extension.is_empty() {
            out.push(stem);
        } else {
            out.push(format!("{stem}.{}", self.extension));
        }
        out
    }

    /// 拼装 POSIX `/` 相对路径文本。
    pub fn to_relative_string(&self, stem_override: Option<&str>) -> String {
        let stem = stem_override.unwrap_or(&self.file_stem);
        let file = if self.extension.is_empty() {
            stem.to_string()
        } else {
            format!("{stem}.{}", self.extension)
        };
        if self.dirs.is_empty() {
            file
        } else {
            format!("{}/{file}", self.dirs.join("/"))
        }
    }
}

/// 解析并校验路径整理模板字符串。
///
/// 约束：
/// - 模板不能为空，且不允许以 `/` 或 `\` 开头（仅允许相对目标根目录的路径）；
/// - `{{...}}` 必须成对闭合且全部为受支持变量名；
/// - 禁止包含 `..` 目录段。
///
/// # 参数
/// - `raw`：原始模板字符串
///
/// # 返回值
/// - `MeloResult<ParsedTemplate>`：已校验的模板对象
pub fn parse_organize_template(raw: &str) -> MeloResult<ParsedTemplate> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MeloError::Message(
            "invalid_template: template must not be empty".to_string(),
        ));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(MeloError::Message(
            "invalid_template: template must be a relative path".to_string(),
        ));
    }

    let normalized = trimmed.replace('\\', "/");
    let raw_segments: Vec<&str> = normalized.split('/').collect();
    let mut segments = Vec::with_capacity(raw_segments.len());

    for seg in raw_segments {
        let seg_trimmed = seg.trim();
        if seg_trimmed.is_empty() {
            return Err(MeloError::Message(
                "invalid_template: empty path segment".to_string(),
            ));
        }
        if seg_trimmed == "." || seg_trimmed == ".." {
            return Err(MeloError::Message(
                "invalid_template: relative traversal segments are forbidden".to_string(),
            ));
        }
        segments.push(parse_segment_parts(seg_trimmed)?);
    }

    Ok(ParsedTemplate {
        normalized,
        segments,
    })
}

/// 解析单段路径中的字面量与 `{{var[:width]}}` 占位符。
fn parse_segment_parts(segment: &str) -> MeloResult<Vec<SegmentPart>> {
    let mut parts = Vec::new();
    let mut rest = segment;

    while !rest.is_empty() {
        if let Some(open_idx) = rest.find("{{") {
            if open_idx > 0 {
                let lit = &rest[..open_idx];
                if lit.contains("}}") {
                    return Err(MeloError::Message(
                        "invalid_template: unmatched closing braces".to_string(),
                    ));
                }
                parts.push(SegmentPart::Literal(lit.to_string()));
            }
            let after_open = &rest[open_idx + 2..];
            let Some(close_idx) = after_open.find("}}") else {
                return Err(MeloError::Message(
                    "invalid_template: unclosed placeholder".to_string(),
                ));
            };
            let expr = after_open[..close_idx].trim();
            if expr.is_empty() {
                return Err(MeloError::Message(
                    "invalid_template: empty placeholder".to_string(),
                ));
            }
            let (var_name, width) = if let Some((name, width_str)) = expr.split_once(':') {
                let parsed = width_str.trim().parse::<usize>().map_err(|_| {
                    MeloError::Message(format!(
                        "invalid_template: invalid width specifier `{width_str}`"
                    ))
                })?;
                if parsed == 0 || parsed > 8 {
                    return Err(MeloError::Message(
                        "invalid_template: width specifier must be within 1..=8".to_string(),
                    ));
                }
                (name, Some(parsed))
            } else {
                (expr, None)
            };

            let Some(var) = TemplateVar::parse(var_name) else {
                return Err(MeloError::Message(format!(
                    "invalid_template: unknown variable `{var_name}`"
                )));
            };
            if width.is_some() && !matches!(var, TemplateVar::TrackNumber | TemplateVar::DiscNumber)
            {
                return Err(MeloError::Message(format!(
                    "invalid_template: width specifier is only supported for track_number/disc_number, got `{var_name}`"
                )));
            }
            parts.push(SegmentPart::Var { var, width });
            rest = &after_open[close_idx + 2..];
        } else {
            if rest.contains("}}") {
                return Err(MeloError::Message(
                    "invalid_template: unmatched closing braces".to_string(),
                ));
            }
            parts.push(SegmentPart::Literal(rest.to_string()));
            break;
        }
    }

    Ok(parts)
}

/// 将单个路径段清洗为跨平台（Linux / macOS / Windows / SMB）安全的文件名或目录名。
///
/// 清洗规则对齐跨平台限制与真实曲库实践：
/// - 替换 `/ \ : * ? " < > |` 与控制字符为 `_`；
/// - 折叠多余空白并修剪首尾空白；
/// - 将前导 `.` 与 `-` 及尾部 `.` 清洗掉（避免隐藏文件、CLI 参数歧义及 Windows 非法尾点）；
/// - 规避 Windows 保留设备名（`CON`、`NUL`、`COM1` 等）；
/// - 保留中日韩等 Unicode 原文，按 UTF-8 字符边界安全截断至 180 字节以内。
///
/// # 参数
/// - `raw`：原始段文本
///
/// # 返回值
/// - `String`：清洗后的安全路径段（可能为空，由调用方按语义回退或省略）
pub fn sanitize_path_segment(raw: &str) -> String {
    let mut mapped = String::with_capacity(raw.len());
    let mut prev_space = false;

    for ch in raw.chars() {
        let replaced = match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if replaced == ' ' {
            if !prev_space {
                mapped.push(' ');
                prev_space = true;
            }
        } else {
            mapped.push(replaced);
            prev_space = false;
        }
    }

    let mut cleaned = mapped.trim().to_string();

    // 去除前导 `.` 或 `-`（避免 Linux 隐藏文件与命令行 `-` 前缀歧义），以及尾部 `.` 与空白
    while cleaned.starts_with('.') || cleaned.starts_with('-') {
        cleaned.remove(0);
        cleaned = cleaned.trim_start().to_string();
    }
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }

    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return String::new();
    }

    // 规避 Windows 保留设备名（忽略大小写及后续点号）
    let stem_upper = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    if WINDOWS_RESERVED_NAMES.contains(&stem_upper.as_str()) {
        cleaned.push('_');
    }

    truncate_utf8_bytes(&cleaned, MAX_SEGMENT_BYTES)
}

/// 按 UTF-8 字符边界截断字符串，并再次修剪可能暴露出来的尾部空格或点号。
fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    let mut out = s[..end].trim_end_matches([' ', '.']).to_string();
    if out.is_empty() {
        out = "_".to_string();
    }
    out
}

/// 去除单段中围绕空可选变量（如缺失的 `track_number`、`year`）产生的孤立括号与冗余分隔符。
fn render_segment_parts(parts: &[SegmentPart], ctx: &OrganizeTemplateContext) -> String {
    #[derive(Clone)]
    struct Token {
        text: String,
        is_literal: bool,
        empty_optional: bool,
    }

    let mut tokens: Vec<Token> = Vec::with_capacity(parts.len());
    for part in parts {
        match part {
            SegmentPart::Literal(lit) => tokens.push(Token {
                text: lit.clone(),
                is_literal: true,
                empty_optional: false,
            }),
            SegmentPart::Var { var, width } => {
                let rendered = resolve_var(var, *width, ctx);
                match rendered {
                    Some(val) if !val.trim().is_empty() => tokens.push(Token {
                        text: val,
                        is_literal: false,
                        empty_optional: false,
                    }),
                    _ => tokens.push(Token {
                        text: String::new(),
                        is_literal: false,
                        empty_optional: var.is_optional_collapsible(),
                    }),
                }
            }
        }
    }

    // 针对每一个空的“可选变量”，折叠其成对空括号与相邻连接分隔符
    let len = tokens.len();
    for i in 0..len {
        if !tokens[i].empty_optional {
            continue;
        }
        // 1. 若前后构成成对空括号（如 `[{{year}}]`、`({{year}})`），剥离括号
        if i > 0 && i + 1 < len && tokens[i - 1].is_literal && tokens[i + 1].is_literal {
            let prev_trimmed = tokens[i - 1].text.trim_end();
            let next_trimmed = tokens[i + 1].text.trim_start();
            let pair_match = (prev_trimmed.ends_with('[') && next_trimmed.starts_with(']'))
                || (prev_trimmed.ends_with('(') && next_trimmed.starts_with(')'))
                || (prev_trimmed.ends_with('【') && next_trimmed.starts_with('】'));
            if pair_match {
                let new_prev = prev_trimmed
                    .chars()
                    .take(prev_trimmed.chars().count().saturating_sub(1))
                    .collect::<String>();
                let new_next = next_trimmed.chars().skip(1).collect::<String>();
                tokens[i - 1].text = new_prev.trim_end().to_string();
                tokens[i + 1].text = new_next.trim_start().to_string();
                continue;
            }
        }

        // 2. 若前面没有有效非空值，则清理后面紧邻的连接符（如 `{{track_number}} - {{title}}` -> `{{title}}`）
        let has_prev_value = tokens[..i]
            .iter()
            .any(|t| !t.empty_optional && !t.text.trim().is_empty());
        let has_next_value = tokens[i + 1..]
            .iter()
            .any(|t| !t.empty_optional && !t.text.trim().is_empty());

        if !has_prev_value && i + 1 < len && tokens[i + 1].is_literal {
            tokens[i + 1].text = strip_leading_connector(&tokens[i + 1].text);
        } else if i > 0
            && tokens[i - 1].is_literal
            && (!has_next_value || (i + 1 < len && tokens[i + 1].is_literal))
        {
            tokens[i - 1].text = strip_trailing_connector(&tokens[i - 1].text);
        }
    }

    let combined: String = tokens.into_iter().map(|t| t.text).collect();
    sanitize_path_segment(&combined)
}

/// 剥离前导连接符（如 `" - "`、`". "`、`"-"`、`"_"`）。
fn strip_leading_connector(raw: &str) -> String {
    let mut s = raw.trim_start();
    while let Some(rest) = s
        .strip_prefix('-')
        .or_else(|| s.strip_prefix('–'))
        .or_else(|| s.strip_prefix('.'))
        .or_else(|| s.strip_prefix('_'))
    {
        s = rest.trim_start();
    }
    s.to_string()
}

/// 剥离尾部连接符（如 `" - "`、`"-"`、`"_"`）。
fn strip_trailing_connector(raw: &str) -> String {
    let mut s = raw.trim_end();
    while let Some(rest) = s
        .strip_suffix('-')
        .or_else(|| s.strip_suffix('–'))
        .or_else(|| s.strip_suffix('.'))
        .or_else(|| s.strip_suffix('_'))
    {
        s = rest.trim_end();
    }
    s.to_string()
}

/// 解析单个模板变量在给定歌曲上下文下的渲染值。
fn resolve_var(
    var: &TemplateVar,
    width: Option<usize>,
    ctx: &OrganizeTemplateContext,
) -> Option<String> {
    match var {
        TemplateVar::Artist => Some(
            ctx.artist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unknown Artist")
                .to_string(),
        ),
        TemplateVar::AlbumArtist => Some(
            ctx.album_artist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    ctx.artist
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("Unknown Artist")
                .to_string(),
        ),
        TemplateVar::Album => Some(
            ctx.album
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unknown Album")
                .to_string(),
        ),
        TemplateVar::Title => {
            let trimmed = ctx.title.trim();
            if !trimmed.is_empty() {
                Some(trimmed.to_string())
            } else if !ctx.original_stem.trim().is_empty() {
                Some(ctx.original_stem.trim().to_string())
            } else {
                Some("Untitled".to_string())
            }
        }
        TemplateVar::TrackNumber => ctx.track_no.filter(|&n| n > 0).map(|n| {
            let w = width.unwrap_or(2);
            format!("{n:0>w$}")
        }),
        TemplateVar::DiscNumber => ctx.disc_no.filter(|&n| n > 0).map(|n| match width {
            Some(w) => format!("{n:0>w$}"),
            None => n.to_string(),
        }),
        TemplateVar::Year => ctx.year.filter(|&y| y > 0).map(|y| y.to_string()),
        TemplateVar::Genre => Some(
            ctx.genre
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unknown Genre")
                .to_string(),
        ),
        TemplateVar::Format => {
            let fmt = ctx.format.trim().to_ascii_lowercase();
            if fmt.is_empty() {
                Some("audio".to_string())
            } else {
                Some(fmt)
            }
        }
        TemplateVar::TopDir => ctx
            .top_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::ParentDir => ctx
            .parent_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::Playlist => Some(
            ctx.playlist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Unassigned")
                .to_string(),
        ),
        TemplateVar::Grouping => ctx
            .grouping
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::Language => ctx
            .language
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::Bpm => ctx.bpm.filter(|&b| b > 0).map(|b| b.to_string()),
        TemplateVar::Tag => ctx
            .primary_tag
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        TemplateVar::CustomField(key) => ctx
            .custom_fields
            .get(key)
            .map(|v| v.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    }
}

/// 将已解析模板渲染为目标相对路径（自动保留原扩展名并清洗所有路径段）。
///
/// # 参数
/// - `template`：已解析的模板
/// - `ctx`：单曲渲染上下文
/// - `original_extension`：原始音频文件扩展名（不含 `.`，保留原有大小写）
///
/// # 返回值
/// - `RenderedRelativePath`：清洗后的目录段与文件名主干
pub fn render_relative_path(
    template: &ParsedTemplate,
    ctx: &OrganizeTemplateContext,
    original_extension: &str,
) -> RenderedRelativePath {
    let mut dirs = Vec::new();
    let total = template.segments.len();

    for (idx, parts) in template.segments.iter().enumerate() {
        let is_last = idx + 1 == total;
        if !is_last {
            // 若该目录段恰好是纯层级变量（`parent_dir` / `grouping` / `tag`），拆分为多级子目录并逐段清洗
            if parts.len() == 1
                && let SegmentPart::Var { var, .. } = &parts[0]
            {
                let multi_level_value = match var {
                    TemplateVar::ParentDir => ctx.parent_dir.as_deref(),
                    TemplateVar::Grouping => ctx.grouping.as_deref(),
                    TemplateVar::Tag => ctx.primary_tag.as_deref(),
                    _ => None,
                };
                if matches!(
                    var,
                    TemplateVar::ParentDir | TemplateVar::Grouping | TemplateVar::Tag
                ) {
                    if let Some(raw_path) = multi_level_value {
                        for sub in raw_path.replace('\\', "/").split('/') {
                            let cleaned = sanitize_path_segment(sub);
                            if !cleaned.is_empty() {
                                dirs.push(cleaned);
                            }
                        }
                    }
                    continue;
                }
            }
            let rendered = render_segment_parts(parts, ctx);
            if !rendered.is_empty() {
                dirs.push(rendered);
            }
        } else {
            let mut stem = render_segment_parts(parts, ctx);
            if stem.is_empty() {
                stem = sanitize_path_segment(&ctx.original_stem);
            }
            if stem.is_empty() {
                stem = "Untitled".to_string();
            }
            return RenderedRelativePath {
                dirs,
                file_stem: stem,
                extension: original_extension.to_string(),
            };
        }
    }

    RenderedRelativePath {
        dirs,
        file_stem: "Untitled".to_string(),
        extension: original_extension.to_string(),
    }
}

/// 从 POSIX 相对路径中提取 `(top_dir, parent_dir)`。
pub(super) fn extract_dir_context(relative_path: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(rel) = relative_path else {
        return (None, None);
    };
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() <= 1 {
        return (None, None);
    }
    let dir_parts = &parts[..parts.len() - 1];
    let top_dir = Some(dir_parts[0].to_string());
    let parent_dir = Some(dir_parts.join("/"));
    (top_dir, parent_dir)
}
