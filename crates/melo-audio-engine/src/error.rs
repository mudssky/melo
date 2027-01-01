use thiserror::Error;

/// 纯 Rust 音频引擎统一错误类型（保持体积紧凑以满足 clippy `result_large_err`）。
#[derive(Debug, Error)]
pub enum AudioEngineError {
    /// 打开或读写音频源文件/临时文件失败。
    #[error("open_audio_failed: {0}")]
    Io(String),
    /// 容器探测或音轨解析失败。
    #[error("probe_audio_failed: {0}")]
    Probe(String),
    /// 解码器构建或解码音频包失败。
    #[error("decode_audio_failed: {0}")]
    Decode(String),
    /// 重采样器初始化或处理失败。
    #[error("resample_failed: {0}")]
    Resample(String),
    /// 音频输出设备不可用或流初始化失败。
    #[error("audio_output_failed: {0}")]
    Output(String),
    /// Seek 定位失败或超时。
    #[error("audio_seek_failed: {0}")]
    Seek(String),
    /// 其他运行时控制错误。
    #[error("{0}")]
    Message(String),
}

/// 音频引擎 Result 别名。
pub type AudioEngineResult<T> = Result<T, AudioEngineError>;
