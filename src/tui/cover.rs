use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use image::GenericImageView;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// 终端支持的封面显示协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverProtocol {
    /// Kitty 图形协议。
    Kitty,
    /// iTerm2 内联图像协议。
    Iterm2,
    /// Sixel 图形协议。
    Sixel,
    /// 不支持图形协议，走 ASCII 色块降级。
    Unsupported,
}

/// 封面最终渲染模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverRenderMode {
    /// 使用终端图形协议（kitty/iterm2/sixel）。
    Graphics(CoverProtocol),
    /// ASCII/半块色块降级。
    AsciiBlocks,
}

/// 单首歌曲在 TUI 进程内的封面槽位状态。
#[derive(Debug, Clone)]
pub enum CoverSlot {
    /// 尚无请求。
    Idle,
    /// 无可用封面路径。
    Missing,
    /// 正在后台解码。
    Loading,
    /// 已就绪。
    Ready(Arc<CoverRaster>),
    /// 加载失败，展示占位。
    Failed {
        /// 用户可见错误摘要。
        message: String,
    },
}

/// 解码后的封面栅格（进程内缓存体）。
#[derive(Debug, Clone)]
pub struct CoverRaster {
    /// 对应歌曲 ID。
    pub song_id: i64,
    /// 来源路径（sidecar）。
    pub source_path: String,
    /// RGB 采样网格：`samples[row][col] = (r,g,b)`。
    pub samples: Vec<Vec<(u8, u8, u8)>>,
    /// 原始图像，供图形协议绘制；测试场景可为空。
    pub image: Option<Arc<image::DynamicImage>>,
}

/// TUI 进程内封面缓存（按 song_id）。
#[derive(Debug, Default, Clone)]
pub struct CoverCache {
    /// song_id -> 槽位。
    slots: HashMap<i64, CoverSlot>,
    /// 当前焦点 song_id（播放中）。
    active_song_id: Option<i64>,
    /// 最大缓存条目数。
    max_entries: usize,
}

/// 后台封面加载结果。
#[derive(Debug, Clone)]
pub struct CoverLoadResult {
    /// 歌曲 ID。
    pub song_id: i64,
    /// 请求时的路径。
    pub source_path: String,
    /// 解码结果。
    pub result: Result<CoverRaster, String>,
}

impl CoverCache {
    /// 创建带容量上限的封面缓存。
    ///
    /// # 参数
    /// - `max_entries`：最大缓存条目数；小于 1 时回落为 1
    ///
    /// # 返回值
    /// - `Self`：空缓存
    pub fn new(max_entries: usize) -> Self {
        Self {
            slots: HashMap::new(),
            active_song_id: None,
            max_entries: max_entries.max(1),
        }
    }

    /// 返回当前焦点歌曲 ID。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<i64>`：焦点歌曲
    pub fn active_song_id(&self) -> Option<i64> {
        self.active_song_id
    }

    /// 设置当前焦点歌曲。
    ///
    /// # 参数
    /// - `song_id`：焦点歌曲；`None` 表示清空
    ///
    /// # 返回值
    /// - 无
    pub fn set_active_song(&mut self, song_id: Option<i64>) {
        self.active_song_id = song_id;
    }

    /// 查询指定歌曲的封面槽位。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `&CoverSlot`：槽位引用；缺失时视为 `Idle`
    pub fn get(&self, song_id: i64) -> &CoverSlot {
        self.slots.get(&song_id).unwrap_or(&CoverSlot::Idle)
    }

    /// 返回当前焦点歌曲的槽位。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&CoverSlot`：焦点槽位
    pub fn active_slot(&self) -> &CoverSlot {
        match self.active_song_id {
            Some(song_id) => self.get(song_id),
            None => &CoverSlot::Idle,
        }
    }

    /// 标记歌曲封面进入加载中。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - 无
    pub fn mark_loading(&mut self, song_id: i64) {
        self.slots.insert(song_id, CoverSlot::Loading);
        self.evict_if_needed(song_id);
    }

    /// 标记歌曲无封面。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - 无
    pub fn mark_missing(&mut self, song_id: i64) {
        self.slots.insert(song_id, CoverSlot::Missing);
        self.evict_if_needed(song_id);
    }

    /// 写入加载结果。
    ///
    /// # 参数
    /// - `result`：后台加载结果
    ///
    /// # 返回值
    /// - 无
    pub fn apply_load_result(&mut self, result: CoverLoadResult) {
        let slot = match result.result {
            Ok(raster) => CoverSlot::Ready(Arc::new(raster)),
            Err(message) => CoverSlot::Failed { message },
        };
        self.slots.insert(result.song_id, slot);
        self.evict_if_needed(result.song_id);
    }

    /// 判断是否已有可用/进行中缓存，避免重复拉起任务。
    ///
    /// # 参数
    /// - `song_id`：歌曲 ID
    ///
    /// # 返回值
    /// - `bool`：true 表示无需再发起加载
    pub fn has_terminal_state(&self, song_id: i64) -> bool {
        !matches!(self.get(song_id), CoverSlot::Idle)
    }

    /// 超限时淘汰非焦点、非 Loading 的旧条目。
    ///
    /// # 参数
    /// - `keep_song_id`：本次必须保留的歌曲
    ///
    /// # 返回值
    /// - 无
    fn evict_if_needed(&mut self, keep_song_id: i64) {
        while self.slots.len() > self.max_entries {
            let victim = self.slots.keys().copied().find(|id| {
                *id != keep_song_id
                    && self.active_song_id != Some(*id)
                    && !matches!(self.get(*id), CoverSlot::Loading)
            });
            let Some(victim) = victim else {
                break;
            };
            self.slots.remove(&victim);
        }
    }
}

/// 基于环境变量探测当前终端支持的图片协议。
///
/// # 参数
/// - `env`：环境变量键值对列表
///
/// # 返回值
/// - `CoverProtocol`：探测出的协议类型
pub fn detect_cover_protocol_from_env(env: &[(String, String)]) -> CoverProtocol {
    let lookup = |key: &str| {
        env.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    };

    // Kitty 窗口 ID 是最稳的探测信号。
    if lookup("KITTY_WINDOW_ID").is_some_and(|value| !value.is_empty()) {
        return CoverProtocol::Kitty;
    }
    if lookup("TERM").is_some_and(|value| value.contains("kitty")) {
        return CoverProtocol::Kitty;
    }
    if lookup("TERM_PROGRAM").is_some_and(|value| value == "iTerm.app") {
        return CoverProtocol::Iterm2;
    }
    if lookup("TERM").is_some_and(|value| value.to_ascii_lowercase().contains("sixel")) {
        return CoverProtocol::Sixel;
    }
    CoverProtocol::Unsupported
}

/// 从进程环境探测封面协议。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `CoverProtocol`：当前进程环境对应的协议
pub fn detect_cover_protocol() -> CoverProtocol {
    let env: Vec<(String, String)> = std::env::vars().collect();
    detect_cover_protocol_from_env(&env)
}

/// 根据协议选择渲染模式。
///
/// # 参数
/// - `protocol`：探测到的协议
///
/// # 返回值
/// - `CoverRenderMode`：最终渲染模式
pub fn render_mode_for(protocol: CoverProtocol) -> CoverRenderMode {
    match protocol {
        CoverProtocol::Kitty | CoverProtocol::Iterm2 | CoverProtocol::Sixel => {
            CoverRenderMode::Graphics(protocol)
        }
        CoverProtocol::Unsupported => CoverRenderMode::AsciiBlocks,
    }
}

/// 基于协议能力和封面路径生成当前详情区要显示的摘要。
///
/// # 参数
/// - `protocol`：已探测到的终端协议
/// - `artwork_path`：可选封面路径
///
/// # 返回值
/// - `String`：当前可显示的封面摘要
pub fn cover_fallback_summary(protocol: CoverProtocol, artwork_path: Option<&str>) -> String {
    match (protocol, artwork_path) {
        (CoverProtocol::Unsupported, Some(_)) => "Cover unsupported in this terminal".to_string(),
        (_, Some(path)) => format!("Cover: {path}"),
        (_, None) => "No cover available".to_string(),
    }
}

/// 从封面槽位生成用户可见摘要行。
///
/// # 参数
/// - `slot`：封面槽位
/// - `protocol`：终端协议
/// - `source_summary`：来自 track content 的来源摘要（可空）
///
/// # 返回值
/// - `String`：摘要文案
pub fn cover_status_summary(
    slot: &CoverSlot,
    protocol: CoverProtocol,
    source_summary: Option<&str>,
) -> String {
    match slot {
        CoverSlot::Idle => source_summary.unwrap_or("No cover available").to_string(),
        CoverSlot::Missing => source_summary.unwrap_or("无封面").to_string(),
        CoverSlot::Loading => "封面加载中...".to_string(),
        CoverSlot::Ready(raster) => {
            let mode = match render_mode_for(protocol) {
                CoverRenderMode::Graphics(_) => "graphics",
                CoverRenderMode::AsciiBlocks => "ascii",
            };
            format!("封面就绪 · {mode} · {}", raster.source_path)
        }
        CoverSlot::Failed { message } => format!("封面加载失败: {message}"),
    }
}

/// 从本地路径同步解码封面栅格。
///
/// # 参数
/// - `song_id`：歌曲 ID
/// - `path`：图片路径
/// - `max_cols`：目标列数（终端单元格）
/// - `max_half_rows`：目标半块行数（每个终端行对应 2 行像素）
///
/// # 返回值
/// - `Result<CoverRaster, String>`：成功返回栅格，失败返回原因
pub fn load_cover_from_path(
    song_id: i64,
    path: &Path,
    max_cols: u32,
    max_half_rows: u32,
) -> Result<CoverRaster, String> {
    let max_cols = max_cols.max(1);
    let max_half_rows = max_half_rows.max(1);
    let image = image::open(path).map_err(|err| format!("open_failed:{err}"))?;
    let samples = sample_image_rgb(&image, max_cols, max_half_rows.saturating_mul(2));
    Ok(CoverRaster {
        song_id,
        source_path: path.to_string_lossy().into_owned(),
        samples,
        image: Some(Arc::new(image)),
    })
}

/// 将图像下采样为固定尺寸的 RGB 网格。
///
/// # 参数
/// - `image`：源图像
/// - `cols`：目标宽
/// - `rows`：目标高（像素行，不是终端半块行）
///
/// # 返回值
/// - `Vec<Vec<(u8,u8,u8)>>`：行优先 RGB 采样
pub fn sample_image_rgb(
    image: &image::DynamicImage,
    cols: u32,
    rows: u32,
) -> Vec<Vec<(u8, u8, u8)>> {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let resized = image.resize_exact(cols, rows, image::imageops::FilterType::Triangle);
    let mut samples = Vec::with_capacity(rows as usize);
    for y in 0..rows {
        let mut row = Vec::with_capacity(cols as usize);
        for x in 0..cols {
            let pixel = resized.get_pixel(x, y).0;
            row.push((pixel[0], pixel[1], pixel[2]));
        }
        samples.push(row);
    }
    samples
}

/// 从合成 RGB 网格构造栅格（测试/无文件路径场景）。
///
/// # 参数
/// - `song_id`：歌曲 ID
/// - `source_path`：逻辑来源路径
/// - `samples`：RGB 网格
///
/// # 返回值
/// - `CoverRaster`：不含原始图像的栅格
pub fn raster_from_samples(
    song_id: i64,
    source_path: impl Into<String>,
    samples: Vec<Vec<(u8, u8, u8)>>,
) -> CoverRaster {
    CoverRaster {
        song_id,
        source_path: source_path.into(),
        samples,
        image: None,
    }
}

/// 将 RGB 网格渲染为带真彩色的半块行（`▀`）。
///
/// # 参数
/// - `samples`：像素网格；相邻两行合并为一个终端行
///
/// # 返回值
/// - `Vec<Line<'static>>`：可直接交给 ratatui Paragraph
pub fn render_ascii_half_blocks(samples: &[Vec<(u8, u8, u8)>]) -> Vec<Line<'static>> {
    if samples.is_empty() {
        return vec![Line::from("┌─ cover ─┐")];
    }
    let width = samples.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return vec![Line::from("┌─ cover ─┐")];
    }

    let mut lines = Vec::new();
    let mut row = 0usize;
    while row < samples.len() {
        let upper = &samples[row];
        let lower = samples.get(row + 1);
        let mut spans = Vec::with_capacity(width);
        for col in 0..width {
            let (ur, ug, ub) = upper.get(col).copied().unwrap_or((0, 0, 0));
            let (lr, lg, lb) = lower
                .and_then(|row_samples| row_samples.get(col).copied())
                .unwrap_or((ur, ug, ub));
            spans.push(Span::styled(
                "▀",
                Style::default()
                    .fg(Color::Rgb(ur, ug, ub))
                    .bg(Color::Rgb(lr, lg, lb)),
            ));
        }
        lines.push(Line::from(spans));
        row += 2;
    }
    lines
}

/// 生成失败/缺失时的固定占位框。
///
/// # 参数
/// - `message`：占位说明
/// - `cols`：占位宽度（字符）
/// - `rows`：占位高度（行）
///
/// # 返回值
/// - `Vec<Line<'static>>`：占位文本行
pub fn render_placeholder_lines(message: &str, cols: u16, rows: u16) -> Vec<Line<'static>> {
    let cols = cols.max(8) as usize;
    let rows = rows.max(3) as usize;
    let inner_width = cols.saturating_sub(2).max(1);
    let mut lines = Vec::with_capacity(rows);
    lines.push(Line::from(format!("┌{}┐", "─".repeat(inner_width))));

    let body_rows = rows.saturating_sub(2).max(1);
    let msg_chars: Vec<char> = message.chars().collect();
    let msg_line = if msg_chars.len() > inner_width {
        msg_chars
            .into_iter()
            .take(inner_width.saturating_sub(1))
            .chain(std::iter::once('…'))
            .collect::<String>()
    } else {
        message.to_string()
    };
    let msg_index = body_rows / 2;
    for index in 0..body_rows {
        if index == msg_index {
            let pad = inner_width.saturating_sub(msg_line.chars().count());
            let left = pad / 2;
            let right = pad - left;
            lines.push(Line::from(format!(
                "│{}{}{}│",
                " ".repeat(left),
                msg_line,
                " ".repeat(right)
            )));
        } else {
            lines.push(Line::from(format!("│{}│", " ".repeat(inner_width))));
        }
    }
    lines.push(Line::from(format!("└{}┘", "─".repeat(inner_width))));
    lines
}

/// 根据槽位生成封面区域应渲染的行。
///
/// # 参数
/// - `slot`：封面槽位
/// - `protocol`：终端协议
/// - `cols`：区域宽
/// - `rows`：区域高
///
/// # 返回值
/// - `Vec<Line<'static>>`：渲染行
pub fn render_cover_lines(
    slot: &CoverSlot,
    protocol: CoverProtocol,
    cols: u16,
    rows: u16,
) -> Vec<Line<'static>> {
    match slot {
        CoverSlot::Ready(raster) => {
            // 图形协议终端仍保留 ASCII 色块作为 ratatui 帧内底图；
            // 真正的 kitty/iterm 叠加由 paint_cover_graphics 在 draw 后尝试。
            let _ = protocol;
            let mut lines = render_ascii_half_blocks(&raster.samples);
            if lines.len() > rows as usize {
                lines.truncate(rows as usize);
            }
            lines
        }
        CoverSlot::Loading => render_placeholder_lines("loading cover", cols, rows),
        CoverSlot::Failed { message } => {
            render_placeholder_lines(&format!("cover error: {message}"), cols, rows)
        }
        CoverSlot::Missing => render_placeholder_lines("no cover", cols, rows),
        CoverSlot::Idle => render_placeholder_lines("cover idle", cols, rows),
    }
}

/// 在支持的终端上尝试用 viuer 绘制图形封面。
///
/// # 参数
/// - `protocol`：终端协议
/// - `image`：已解码图像
/// - `x`：左上角列
/// - `y`：左上角行
/// - `width`：单元格宽度
/// - `height`：单元格高度
///
/// # 返回值
/// - `bool`：true 表示已成功提交图形协议绘制
pub fn paint_cover_graphics(
    protocol: CoverProtocol,
    image: &image::DynamicImage,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> bool {
    if matches!(render_mode_for(protocol), CoverRenderMode::AsciiBlocks) {
        return false;
    }
    if width == 0 || height == 0 {
        return false;
    }

    let config = viuer::Config {
        absolute_offset: true,
        x,
        y: i16::try_from(y).unwrap_or(i16::MAX),
        width: Some(u32::from(width)),
        height: Some(u32::from(height)),
        // 由上层协议探测决定，这里关闭 viuer 内部再探测，避免与我们的模式冲突。
        // viuer 在不支持时会自己退半块；我们只在 Graphics 模式调用。
        transparent: false,
        ..Default::default()
    };

    viuer::print(image, &config).is_ok()
}

/// 从 track content 摘要中提取可加载的本地封面路径。
///
/// # 参数
/// - `source_kind`：来源类型
/// - `source_path`：来源路径
///
/// # 返回值
/// - `Option<String>`：可直接 `image::open` 的路径
pub fn resolvable_cover_path(source_kind: &str, source_path: Option<&str>) -> Option<String> {
    if source_kind != "sidecar" {
        return None;
    }
    let path = source_path
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    let candidate = Path::new(path);
    if candidate.is_file() {
        Some(path.to_string())
    } else {
        // 路径存在于 DB 但文件暂不可达时仍返回，让加载路径给出失败占位。
        Some(path.to_string())
    }
}

#[cfg(test)]
mod tests;
