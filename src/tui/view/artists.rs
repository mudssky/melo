//! Artists 视图状态。

use crate::api::library::LibraryArtistItem;
use crate::tui::view::SongRow;

/// Artists 列表 + 联动歌曲状态。
#[derive(Debug, Clone, Default)]
pub struct ArtistsState {
    /// 艺术家列表。
    pub items: Vec<LibraryArtistItem>,
    /// 选中艺术家下标。
    pub selected: usize,
    /// 联动歌曲。
    pub songs: Vec<SongRow>,
    /// 选中歌曲下标。
    pub song_selected: usize,
    /// 列表是否加载中。
    pub loading: bool,
    /// 联动歌曲是否加载中。
    pub songs_loading: bool,
    /// 错误信息。
    pub error: Option<String>,
    /// 是否已加载列表。
    pub loaded: bool,
}

impl ArtistsState {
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

    /// 移动艺术家选择。
    ///
    /// # 参数
    /// - `delta`：偏移
    ///
    /// # 返回值
    /// - `bool`：选择变化时为 true
    pub fn move_selection(&mut self, delta: isize) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let next = if delta.is_negative() {
            self.selected.saturating_sub(delta.unsigned_abs())
        } else {
            (self.selected + delta as usize).min(self.items.len() - 1)
        };
        if next == self.selected {
            return false;
        }
        self.selected = next;
        self.songs.clear();
        self.song_selected = 0;
        true
    }

    /// 跳转艺术家选择。
    ///
    /// # 参数
    /// - `index`：目标下标
    ///
    /// # 返回值
    /// - `bool`：选择变化时为 true
    pub fn jump_selection(&mut self, index: usize) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let next = index.min(self.items.len() - 1);
        if next == self.selected {
            return false;
        }
        self.selected = next;
        self.songs.clear();
        self.song_selected = 0;
        true
    }

    /// 移动联动歌曲选择。
    ///
    /// # 参数
    /// - `delta`：偏移
    ///
    /// # 返回值
    /// - 无
    pub fn move_song_selection(&mut self, delta: isize) {
        if self.songs.is_empty() {
            return;
        }
        let next = if delta.is_negative() {
            self.song_selected.saturating_sub(delta.unsigned_abs())
        } else {
            (self.song_selected + delta as usize).min(self.songs.len() - 1)
        };
        self.song_selected = next;
    }

    /// 当前选中艺术家。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<&LibraryArtistItem>`：选中项
    pub fn selected_artist(&self) -> Option<&LibraryArtistItem> {
        self.items.get(self.selected)
    }

    /// 当前选中联动歌曲。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Option<&SongRow>`：选中歌曲
    pub fn selected_song(&self) -> Option<&SongRow> {
        self.songs.get(self.song_selected)
    }

    /// 写入艺术家列表。
    ///
    /// # 参数
    /// - `items`：艺术家
    ///
    /// # 返回值
    /// - 无
    pub fn apply_items(&mut self, items: Vec<LibraryArtistItem>) {
        self.items = items;
        self.selected = 0;
        self.songs.clear();
        self.song_selected = 0;
        self.loading = false;
        self.error = None;
        self.loaded = true;
    }

    /// 写入联动歌曲。
    ///
    /// # 参数
    /// - `songs`：歌曲行
    ///
    /// # 返回值
    /// - 无
    pub fn apply_songs(&mut self, songs: Vec<SongRow>) {
        self.songs = songs;
        self.song_selected = 0;
        self.songs_loading = false;
    }

    /// 标记列表加载中。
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

    /// 标记联动歌曲加载中。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn mark_songs_loading(&mut self) {
        self.songs_loading = true;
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
        self.songs_loading = false;
        self.error = Some(message.into());
    }
}
