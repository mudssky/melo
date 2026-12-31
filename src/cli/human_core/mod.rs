// Synced from modules/modules/cli-human/rust; edit upstream and re-sync.
//! 零依赖 CLI 人类可读终端格式化原语（Spec v1）。
//!
//! 约束：
//! - 仅依赖 Rust 标准库，不引用任何宿主业务类型；
//! - 统一提供字节、千分位、时长、耗时、百分比、分辨率与 CJK 宽字符对齐表格。

#[cfg(test)]
mod tests;

/// 表格列对齐方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// 左对齐（文本列）。
    Left,
    /// 右对齐（数值列）。
    Right,
}

/// 将字节数格式化为人类易读的动态单位（`B` / `KB` / `MB` / `GB`）。
///
/// # 参数
/// - `bytes`：原始字节数
///
/// # 返回值
/// - `String`：带合适单位的字符串（如 `645.4 KB`、`5.43 MB`、`194.4 MB`、`2.00 GB`）
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MIB {
        format!("{:.1} KB", b / KIB)
    } else if b < 10.0 * MIB {
        format!("{:.2} MB", b / MIB)
    } else if b < GIB {
        format!("{:.1} MB", b / MIB)
    } else {
        format!("{:.2} GB", b / GIB)
    }
}

/// 为非负整数添加千分位逗号（如 `3370` → `3,370`）。
///
/// # 参数
/// - `n`：无符号整数
///
/// # 返回值
/// - `String`：带千分位分隔符的字符串
pub fn format_count(n: u64) -> String {
    let digits = n.to_string();
    let len = digits.len();
    if len <= 3 {
        return digits;
    }
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// 将秒数格式化为 `mm:ss` 或 `h:mm:ss`；非有限或负数返回 `"-"`。
///
/// # 参数
/// - `seconds`：时长秒数
///
/// # 返回值
/// - `String`：格式化时长
pub fn format_duration_secs(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "-".to_string();
    }
    let total = seconds.round() as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

/// 将毫秒耗时格式化为 `ms` / `s` / `m s`。
///
/// # 参数
/// - `ms`：耗时毫秒
///
/// # 返回值
/// - `String`：人类可读耗时
pub fn format_elapsed_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.1} s", (ms as f64) / 1000.0)
    } else {
        let total_secs = ms / 1000;
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins}m {secs}s")
    }
}

/// 计算百分比并格式化为一位小数（如 `98.9%`，分母为 0 返回 `0.0%`）。
///
/// # 参数
/// - `part`：分子
/// - `total`：分母
///
/// # 返回值
/// - `String`：百分比字符串
pub fn format_percent(part: u64, total: u64) -> String {
    if total == 0 {
        return "0.0%".to_string();
    }
    format!("{:.1}%", (part as f64) * 100.0 / (total as f64))
}

/// 格式化图片分辨率（如 `1600×1600`，缺失或非正数返回 `"-"`）。
///
/// # 参数
/// - `width`：可选宽度
/// - `height`：可选高度
///
/// # 返回值
/// - `String`：分辨率文本
pub fn format_dimensions(width: Option<u32>, height: Option<u32>) -> String {
    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => format!("{w}×{h}"),
        _ => "-".to_string(),
    }
}

/// 计算终端显示列宽（将中日韩宽字符、全角标点与常见 Emoji 计为 2 列）。
///
/// # 参数
/// - `text`：输入字符串
///
/// # 返回值
/// - `usize`：近似终端列宽
pub fn display_width(text: &str) -> usize {
    text.chars().map(char_display_width).sum()
}

fn char_display_width(ch: char) -> usize {
    let cp = ch as u32;
    if ch.is_control() {
        return 0;
    }
    let is_wide = matches!(
        cp,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x2FFFD
    );
    if is_wide { 2 } else { 1 }
}

/// 按终端显示列宽截断过长文本并追加 `…`。
///
/// # 参数
/// - `text`：原始文本
/// - `max_width`：允许的最大终端显示列宽
///
/// # 返回值
/// - `String`：不超宽的展示文本
pub fn truncate_display(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_string();
    }
    if max_width <= 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    let limit = max_width - 1;
    for ch in text.chars() {
        let w = char_display_width(ch);
        if used + w > limit {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

fn pad_cell(text: &str, width: usize, align: Align) -> String {
    let w = display_width(text);
    if w >= width {
        return text.to_string();
    }
    let pad = " ".repeat(width - w);
    match align {
        Align::Left => format!("{text}{pad}"),
        Align::Right => format!("{pad}{text}"),
    }
}

/// 渲染支持 CJK 宽字符对齐的轻量终端表格。
///
/// # 参数
/// - `headers`：表头及列对齐方式
/// - `rows`：数据行
/// - `indent`：每行左侧缩进前缀
///
/// # 返回值
/// - `String`：多行对齐表格文本
pub fn render_table(headers: &[(&str, Align)], rows: &[Vec<String>], indent: &str) -> String {
    let col_count = headers.len();
    let mut widths: Vec<usize> = headers.iter().map(|(h, _)| display_width(h)).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(col_count) {
            widths[i] = widths[i].max(display_width(cell));
        }
    }

    let mut out = String::new();
    out.push_str(indent);
    for (i, (header, align)) in headers.iter().enumerate() {
        if i > 0 {
            out.push_str("  ");
        }
        if i + 1 == col_count && *align == Align::Left {
            out.push_str(header);
        } else {
            out.push_str(&pad_cell(header, widths[i], *align));
        }
    }
    out.push('\n');

    out.push_str(indent);
    for (i, &w) in widths.iter().enumerate() {
        if i > 0 {
            out.push_str("  ");
        }
        out.push_str(&"-".repeat(w.max(2)));
    }
    out.push('\n');

    for row in rows {
        out.push_str(indent);
        for (i, (_, align)) in headers.iter().enumerate() {
            if i > 0 {
                out.push_str("  ");
            }
            let cell = row.get(i).map(String::as_str).unwrap_or("");
            if i + 1 == col_count && *align == Align::Left {
                out.push_str(cell);
            } else {
                out.push_str(&pad_cell(cell, widths[i], *align));
            }
        }
        out.push('\n');
    }

    while out.ends_with('\n') {
        out.pop();
    }
    out
}
