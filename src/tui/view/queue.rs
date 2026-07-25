//! Queue 视图状态（数据主体来自 WS/player 快照）。

/// Queue 视图本地选择状态。
#[derive(Debug, Clone, Default)]
pub struct QueueState {
    /// 当前选中队列项下标。
    pub selected: usize,
}

impl QueueState {
    /// 按队列长度夹紧选择。
    ///
    /// # 参数
    /// - `len`：队列长度
    ///
    /// # 返回值
    /// - 无
    pub fn clamp_to_len(&mut self, len: usize) {
        if len == 0 {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(len - 1);
        }
    }

    /// 移动选择。
    ///
    /// # 参数
    /// - `delta`：偏移
    /// - `len`：队列长度
    ///
    /// # 返回值
    /// - 无
    pub fn move_selection(&mut self, delta: isize, len: usize) {
        if len == 0 {
            self.selected = 0;
            return;
        }
        let next = if delta.is_negative() {
            self.selected.saturating_sub(delta.unsigned_abs())
        } else {
            (self.selected + delta as usize).min(len - 1)
        };
        self.selected = next;
    }

    /// 跳转选择。
    ///
    /// # 参数
    /// - `index`：目标下标
    /// - `len`：队列长度
    ///
    /// # 返回值
    /// - 无
    pub fn jump_selection(&mut self, index: usize, len: usize) {
        if len == 0 {
            self.selected = 0;
            return;
        }
        self.selected = index.min(len - 1);
    }
}
