//! Settings 只读视图状态。

/// Settings 视图状态。
#[derive(Debug, Clone, Default)]
pub struct SettingsState {
    /// 展平后的配置行。
    pub lines: Vec<String>,
    /// 选中行。
    pub selected: usize,
    /// 是否加载中。
    pub loading: bool,
    /// 错误信息。
    pub error: Option<String>,
    /// 是否已加载。
    pub loaded: bool,
}

impl SettingsState {
    /// 是否需要首次加载。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：需要时为 true
    pub fn needs_initial_load(&self) -> bool {
        !self.loaded && !self.loading
    }

    /// 移动选择。
    ///
    /// # 参数
    /// - `delta`：偏移
    ///
    /// # 返回值
    /// - 无
    pub fn move_selection(&mut self, delta: isize) {
        if self.lines.is_empty() {
            return;
        }
        let next = if delta.is_negative() {
            self.selected.saturating_sub(delta.unsigned_abs())
        } else {
            (self.selected + delta as usize).min(self.lines.len() - 1)
        };
        self.selected = next;
    }

    /// 跳转选择。
    ///
    /// # 参数
    /// - `index`：目标下标
    ///
    /// # 返回值
    /// - 无
    pub fn jump_selection(&mut self, index: usize) {
        if self.lines.is_empty() {
            self.selected = 0;
            return;
        }
        self.selected = index.min(self.lines.len() - 1);
    }

    /// 写入配置行。
    ///
    /// # 参数
    /// - `lines`：配置行
    ///
    /// # 返回值
    /// - 无
    pub fn apply_lines(&mut self, lines: Vec<String>) {
        self.lines = lines;
        self.selected = 0;
        self.loading = false;
        self.error = None;
        self.loaded = true;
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
}
