//! 边下边播渐进式音频数据源（`ProgressiveFileSource`）。
//!
//! 将后台 HTTP 流持续追加写入临时文件，前端 Symphonia 解码线程通过独立只读句柄边读边播，
//! 支持任意位置 `Seek`（已下载区间瞬时命中，未下载区间按条件变量平滑等待）与即时取消。

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Condvar, Mutex};

use symphonia::core::io::MediaSource;
use tempfile::NamedTempFile;

struct ProgressiveState {
    written: u64,
    total_len: Option<u64>,
    eof: bool,
    cancelled: bool,
    error: Option<String>,
}

struct ProgressiveShared {
    /// 保活临时文件，直到读写双方全部释放后再由 OS/tempfile 自动清理。
    _temp_file: NamedTempFile,
    state: Mutex<ProgressiveState>,
    condvar: Condvar,
}

/// 渐进式流式源的轻量取消句柄（可跨线程调用以即时打断阻塞中的读/Seek 与后台下载）。
#[derive(Clone)]
pub struct ProgressiveCancelHandle {
    shared: Arc<ProgressiveShared>,
}

impl ProgressiveCancelHandle {
    /// 标记流已取消并唤醒所有等待数据的读取或 Seek 操作。
    pub fn cancel(&self) {
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.cancelled = true;
        self.shared.condvar.notify_all();
    }

    /// 返回当前是否已被取消。
    pub fn is_cancelled(&self) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .cancelled
    }
}

/// 后台下载线程持有的顺序写入端。
pub struct ProgressiveFileWriter {
    writer_file: File,
    shared: Arc<ProgressiveShared>,
    finished: bool,
}

impl ProgressiveFileWriter {
    /// 更新已知总字节长度（通常来自 HTTP `Content-Length` 响应头）。
    pub fn set_total_len(&self, total_len: Option<u64>) {
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.total_len = total_len;
        self.shared.condvar.notify_all();
    }

    /// 检查读取端或外部控制器是否已发起取消。
    pub fn is_cancelled(&self) -> bool {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .cancelled
    }

    /// 追加写入一段网络字节并唤醒等待中的解码读取线程。
    ///
    /// # 参数
    /// - `chunk`：本次收到的原始字节切片
    ///
    /// # 返回值
    /// - `io::Result<()>`：若已被取消返回 `ErrorKind::BrokenPipe`
    pub fn write_chunk(&mut self, chunk: &[u8]) -> io::Result<()> {
        if self.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "progressive_source_cancelled",
            ));
        }
        if chunk.is_empty() {
            return Ok(());
        }
        self.writer_file.write_all(chunk)?;
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.written = state.written.saturating_add(chunk.len() as u64);
        self.shared.condvar.notify_all();
        Ok(())
    }

    /// 标记下载正常结束（EOF）并通知读取端。
    pub fn finish(mut self) {
        self.finished = true;
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.eof = true;
        if state.total_len.is_none() {
            state.total_len = Some(state.written);
        }
        self.shared.condvar.notify_all();
    }

    /// 标记后台下载出错并唤醒等待中的读取端返回错误。
    pub fn fail(mut self, message: impl Into<String>) {
        self.finished = true;
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.error.is_none() {
            state.error = Some(message.into());
        }
        state.eof = true;
        self.shared.condvar.notify_all();
    }
}

impl Drop for ProgressiveFileWriter {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state.eof {
            if !state.cancelled && state.error.is_none() {
                state.error = Some("progressive_stream_aborted".to_string());
            }
            state.eof = true;
        }
        self.shared.condvar.notify_all();
    }
}

/// 供 `symphonia` 解码器消费的渐进式可 Seek `MediaSource`。
///
/// 使用独立只读 `File` 句柄维护自己的读取游标，与写入端互不干扰内核文件偏移。
pub struct ProgressiveFileSource {
    reader_file: File,
    pos: u64,
    file_pos: u64,
    shared: Arc<ProgressiveShared>,
}

impl ProgressiveFileSource {
    /// 获取取消句柄，供上层播放器在切歌/停止时立即打断阻塞读取与后台下载。
    pub fn cancel_handle(&self) -> ProgressiveCancelHandle {
        ProgressiveCancelHandle {
            shared: Arc::clone(&self.shared),
        }
    }

    /// 读取当前已写入的字节数（便于监控与测试）。
    pub fn written_bytes(&self) -> u64 {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .written
    }
}

impl Drop for ProgressiveFileSource {
    fn drop(&mut self) {
        let mut state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.cancelled = true;
        self.shared.condvar.notify_all();
    }
}

impl Read for ProgressiveFileSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            let available = {
                let mut state = self
                    .shared
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                loop {
                    if state.cancelled {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "progressive_source_cancelled",
                        ));
                    }
                    if self.pos < state.written {
                        break (state.written - self.pos) as usize;
                    }
                    if let Some(ref err) = state.error {
                        return Err(io::Error::other(err.clone()));
                    }
                    if state.eof {
                        return Ok(0);
                    }
                    state = self
                        .shared
                        .condvar
                        .wait(state)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
            };

            let to_read = buf.len().min(available);
            if self.file_pos != self.pos {
                self.reader_file.seek(SeekFrom::Start(self.pos))?;
                self.file_pos = self.pos;
            }
            let n = self.reader_file.read(&mut buf[..to_read])?;
            self.pos = self.pos.saturating_add(n as u64);
            self.file_pos = self.pos;
            if n > 0 {
                return Ok(n);
            }
        }
    }
}

impl Seek for ProgressiveFileSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let target: i128 = match pos {
            SeekFrom::Start(offset) => i128::from(offset),
            SeekFrom::Current(delta) => i128::from(self.pos) + i128::from(delta),
            SeekFrom::End(delta) => {
                let len = {
                    let mut state = self
                        .shared
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    loop {
                        if state.cancelled {
                            return Err(io::Error::new(
                                io::ErrorKind::Interrupted,
                                "progressive_source_cancelled",
                            ));
                        }
                        if let Some(total) = state.total_len {
                            break total;
                        }
                        if state.eof {
                            if let Some(ref err) = state.error {
                                return Err(io::Error::other(err.clone()));
                            }
                            break state.written;
                        }
                        state = self
                            .shared
                            .condvar
                            .wait(state)
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                };
                i128::from(len) + i128::from(delta)
            }
        };

        if target < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid_negative_seek_position",
            ));
        }
        let next_pos = u64::try_from(target)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "seek_position_overflow"))?;
        self.pos = next_pos;
        Ok(self.pos)
    }
}

impl MediaSource for ProgressiveFileSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        let state = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state
            .total_len
            .or_else(|| if state.eof { Some(state.written) } else { None })
    }
}

/// 创建一对配套的渐进式临时文件读取源与写入器。
///
/// # 参数
/// - `total_len`：可选总字节数（如已知 HTTP `Content-Length`）
///
/// # 返回值
/// - `io::Result<(ProgressiveFileSource, ProgressiveFileWriter)>`：成对的读源与写端
pub fn create_progressive_file_source(
    total_len: Option<u64>,
) -> io::Result<(ProgressiveFileSource, ProgressiveFileWriter)> {
    let temp_file = tempfile::Builder::new()
        .prefix("melo-stream-")
        .suffix(".tmp")
        .tempfile()?;
    let writer_file = File::options().write(true).open(temp_file.path())?;
    let reader_file = File::open(temp_file.path())?;

    let shared = Arc::new(ProgressiveShared {
        _temp_file: temp_file,
        state: Mutex::new(ProgressiveState {
            written: 0,
            total_len,
            eof: false,
            cancelled: false,
            error: None,
        }),
        condvar: Condvar::new(),
    });

    let source = ProgressiveFileSource {
        reader_file,
        pos: 0,
        file_pos: 0,
        shared: Arc::clone(&shared),
    };
    let writer = ProgressiveFileWriter {
        writer_file,
        shared,
        finished: false,
    };
    Ok((source, writer))
}

#[cfg(test)]
mod tests;
