//! Songs 视图状态。

use crate::tui::view::SongRow;
use crate::tui::view::fetch::DEFAULT_PAGE_LIMIT;

/// Songs 视图分页状态。
#[derive(Debug, Clone)]
pub struct SongsState {
    /// 已加载歌曲。
    pub items: Vec<SongRow>,
    /// 命中总数。
    pub total: usize,
    /// 分页 limit。
    pub limit: u32,
    /// 下一页 offset。
    pub offset: u32,
    /// 当前选中下标。
    pub selected: usize,
    /// 是否正在加载。
    pub loading: bool,
    /// 最近错误。
    pub error: Option<String>,
    /// 是否至少成功加载过一次。
    pub loaded: bool,
}

impl Default for SongsState {
    /// 创建默认 Songs 状态。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：空状态
    fn default() -> Self {
        Self {
            items: Vec::new(),
            total: 0,
            limit: DEFAULT_PAGE_LIMIT,
            offset: 0,
            selected: 0,
            loading: false,
            error: None,
            loaded: false,
        }
    }
}

impl SongsState {
    /// 是否需要进入视图时首次拉取。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：需要拉取时为 true
    pub fn needs_initial_load(&self) -> bool {
        !self.loaded && !self.loading
    }

    /// 是否接近列表末尾、应触发下一页。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：应分页时为 true
    pub fn should_load_more(&self) -> bool {
        !self.loading
            && self.loaded
            && self.error.is_none()
            && self.items.len() < self.total
            && self.selected + 5 >= self.items.len()
    }

    /// 移动选择。
    ///
    /// # 参数
    /// - `delta`：偏移量
    ///
    /// # 返回值
    /// - 无
    pub fn move_selection(&mut self, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        let next = if delta.is_negative() {
            self.selected.saturating_sub(delta.unsigned_abs())
        } else {
            (self.selected + delta as usize).min(self.items.len() - 1)
        };
        self.selected = next;
    }

    /// 跳转到指定下标。
    ///
    /// # 参数
    /// - `index`：目标下标
    ///
    /// # 返回值
    /// - 无
    pub fn jump_selection(&mut self, index: usize) {
        if self.items.is_empty() {
            self.selected = 0;
            return;
        }
        self.selected = index.min(self.items.len() - 1);
    }

    /// 写入一页结果（首屏或追加）。
    ///
    /// # 参数
    /// - `rows`：本页行
    /// - `total`：总数
    /// - `offset`：本页 offset
    /// - `append`：是否追加
    ///
    /// # 返回值
    /// - 无
    pub fn apply_page(&mut self, rows: Vec<SongRow>, total: usize, offset: u32, append: bool) {
        self.total = total;
        self.offset = offset + rows.len() as u32;
        self.loading = false;
        self.error = None;
        self.loaded = true;
        if append {
            self.items.extend(rows);
        } else {
            self.items = rows;
            self.selected = 0;
        }
        if self.selected >= self.items.len() {
            self.selected = self.items.len().saturating_sub(1);
        }
    }

    /// 标记加载中。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn mark_loading(&mut self) {
        self.loading = true;
        self.error = None;
    }

    /// 写入错误。
    ///
    /// # 参数
    /// - `message`：错误信息
    ///
    /// # 返回值
    /// - 无
    pub fn mark_error(&mut self, message: impl Into<String>) {
        self.loading = false;
        self.error = Some(message.into());
    }

    /// 当前选中歌曲。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<&SongRow>`：选中行
    pub fn selected_song(&self) -> Option<&SongRow> {
        self.items.get(self.selected)
    }
}
