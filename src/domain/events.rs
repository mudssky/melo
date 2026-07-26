use tokio::sync::broadcast;

/// 媒体库变更事件（经 `/api/ws/library` 推送）。
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LibraryEvent {
    /// 一次扫描完成。
    ScanCompleted {
        /// 本次入库/处理的曲目数。
        queued_count: usize,
        /// 扫描来源标签（通常是路径）。
        source_label: String,
    },
    /// 单曲元数据更新（预留，当前可 stub）。
    SongUpdated {
        /// 歌曲 ID。
        song_id: i64,
    },
}

/// 歌单变更动作。
#[derive(Debug, Clone, Copy, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlaylistMutationAction {
    /// 新建歌单。
    Created,
    /// 删除歌单。
    Deleted,
    /// 重命名歌单。
    Renamed,
    /// 向歌单添加歌曲。
    Added,
    /// 从歌单移除歌曲。
    Removed,
    /// smart 歌单按规则同步成员。
    Synced,
}

/// 歌单变更事件（经 `/api/ws/playlists` 推送）。
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlaylistEvent {
    /// 歌单结构发生变更。
    PlaylistMutated {
        /// 歌单名（重命名后为新名）。
        name: String,
        /// 歌单类型，如 `static`。
        kind: String,
        /// 变更动作。
        action: PlaylistMutationAction,
    },
}

/// 库/歌单领域事件总线。
///
/// 基于 `tokio::sync::broadcast`：无订阅方时 `send` 仅返回错误并丢弃，零额外成本。
#[derive(Clone, Debug)]
pub struct EventBus {
    library_tx: broadcast::Sender<LibraryEvent>,
    playlist_tx: broadcast::Sender<PlaylistEvent>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    /// 创建新的事件总线。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：可克隆共享的事件总线
    pub fn new() -> Self {
        // 容量仅缓冲短时突发；订阅方滞后会收到 Lagged 并自行跳过。
        let (library_tx, _) = broadcast::channel(64);
        let (playlist_tx, _) = broadcast::channel(64);
        Self {
            library_tx,
            playlist_tx,
        }
    }

    /// 发布媒体库事件；无订阅方时静默丢弃。
    ///
    /// # 参数
    /// - `event`：媒体库事件
    ///
    /// # 返回值
    /// - 无
    pub fn publish_library(&self, event: LibraryEvent) {
        let _ = self.library_tx.send(event);
    }

    /// 发布歌单事件；无订阅方时静默丢弃。
    ///
    /// # 参数
    /// - `event`：歌单事件
    ///
    /// # 返回值
    /// - 无
    pub fn publish_playlist(&self, event: PlaylistEvent) {
        let _ = self.playlist_tx.send(event);
    }

    /// 订阅媒体库事件流。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `broadcast::Receiver<LibraryEvent>`：订阅接收端
    pub fn subscribe_library(&self) -> broadcast::Receiver<LibraryEvent> {
        self.library_tx.subscribe()
    }

    /// 订阅歌单事件流。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `broadcast::Receiver<PlaylistEvent>`：订阅接收端
    pub fn subscribe_playlist(&self) -> broadcast::Receiver<PlaylistEvent> {
        self.playlist_tx.subscribe()
    }
}

#[cfg(test)]
mod tests;
