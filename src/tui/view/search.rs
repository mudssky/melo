//! Search 视图状态。

use crate::tui::view::SongRow;

/// Search 输入与结果状态。
#[derive(Debug, Clone, Default)]
pub struct SearchState {
    /// 当前输入。
    pub query: String,
    /// 最近一次提交的查询。
    pub submitted_query: String,
    /// 结果列表。
    pub results: Vec<SongRow>,
    /// 选中结果下标。
    pub selected: usize,
    /// 是否加载中。
    pub loading: bool,
    /// 错误信息。
    pub error: Option<String>,
}

impl SearchState {
    /// 向查询追加字符。
    ///
    /// # 参数
    /// - `ch`：字符
    ///
    /// # 返回值
    /// - 无
    pub fn push_char(&mut self, ch: char) {
        self.query.push(ch);
    }

    /// 删除查询末尾字符。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn backspace(&mut self) {
        self.query.pop();
    }

    /// 清空查询。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn clear_query(&mut self) {
        self.query.clear();
    }

    /// 移动结果选择。
    ///
    /// # 参数
    /// - `delta`：偏移
    ///
    /// # 返回值
    /// - 无
    pub fn move_selection(&mut self, delta: isize) {
        if self.results.is_empty() {
            return;
        }
        let next = if delta.is_negative() {
            self.selected.saturating_sub(delta.unsigned_abs())
        } else {
            (self.selected + delta as usize).min(self.results.len() - 1)
        };
        self.selected = next;
    }

    /// 跳转结果选择。
    ///
    /// # 参数
    /// - `index`：目标下标
    ///
    /// # 返回值
    /// - 无
    pub fn jump_selection(&mut self, index: usize) {
        if self.results.is_empty() {
            self.selected = 0;
            return;
        }
        self.selected = index.min(self.results.len() - 1);
    }

    /// 标记开始搜索。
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

    /// 写入搜索结果。
    ///
    /// # 参数
    /// - `query`：提交的查询
    /// - `rows`：结果行
    ///
    /// # 返回值
    /// - 无
    pub fn apply_results(&mut self, query: String, rows: Vec<SongRow>) {
        self.submitted_query = query;
        self.results = rows;
        self.selected = 0;
        self.loading = false;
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

    /// 当前选中结果。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<&SongRow>`：选中行
    pub fn selected_song(&self) -> Option<&SongRow> {
        self.results.get(self.selected)
    }
}
