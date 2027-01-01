use thiserror::Error;

/// Melo 的统一错误类型。
#[derive(Debug, Error)]
pub enum MeloError {
    /// 曲库索引中不存在指定歌曲。
    #[error("song_not_found:{0}")]
    SongNotFound(i64),
    /// 文件已移除或挂载已丢失。
    #[error("audio_file_missing")]
    AudioFileMissing,
    /// 全局或单目录只读策略不允许写入。
    #[error("library_read_only: write blocked")]
    LibraryReadOnly,

    /// 兜底字符串错误，后续再按领域细分。
    #[error("{0}")]
    Message(String),
}

/// 项目级 Result 别名。
pub type MeloResult<T> = Result<T, MeloError>;

impl From<melo_audio_engine::AudioEngineError> for MeloError {
    fn from(err: melo_audio_engine::AudioEngineError) -> Self {
        Self::Message(err.to_string())
    }
}
