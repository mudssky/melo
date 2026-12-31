// Synced from modules/modules/filelock/rust; edit upstream and re-sync.
//! 零第三方依赖的同文件系统原子写回与临时文件清理守卫（Spec v1）。
//!
//! 约束：仅依赖 Rust 标准库，不引用任何宿主业务类型，支持 Copy-and-Sync 整目录复制。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(test)]
mod tests;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// 临时文件 RAII 清理守卫：离开作用域前若未调用 `disarm()`，自动删除临时文件。
pub struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    /// 创建绑定到指定临时文件路径的清理守卫。
    ///
    /// # 参数
    /// - `path`：临时文件路径
    ///
    /// # 返回值
    /// - `Self`：RAII 清理守卫
    pub fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    /// 返回当前托管的临时文件路径（解除前有效）。
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// 原子替换成功后解除清理守卫，避免误删已落盘目标文件。
    pub fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// 在目标文件同目录下生成唯一临时文件路径（保留原扩展名，确保同一文件系统可原子 rename）。
///
/// # 参数
/// - `target`：目标文件路径
/// - `tag`：临时文件标识短前缀（如 `"melo"` 或 `"mkit"`）
///
/// # 返回值
/// - `PathBuf`：同目录唯一临时文件路径
pub fn build_sibling_temp_path(target: &Path, tag: &str) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let ext = target.extension().and_then(|e| e.to_str());
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    match ext {
        Some(ext) if !ext.is_empty() => {
            parent.join(format!(".{stem}.{tag}-tmp-{pid}-{nanos}-{seq}.{ext}"))
        }
        _ => parent.join(format!(".{stem}.{tag}-tmp-{pid}-{nanos}-{seq}")),
    }
}

/// 在目标文件同目录创建唯一临时文件、写入完整字节、`sync_all` 后原子替换目标文件。
///
/// 若目标文件已存在，会继承其原有权限；任一步失败均由 `TempFileGuard` 自动清理临时文件。
///
/// # 参数
/// - `target`：目标文件路径
/// - `bytes`：待写入完整字节切片
///
/// # 返回值
/// - `io::Result<()>`：原子写回结果
pub fn write_bytes_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let existing_perms = fs::metadata(target).ok().map(|m| m.permissions());
    let tmp_path = build_sibling_temp_path(target, "atomic");
    let mut guard = TempFileGuard::new(tmp_path.clone());

    {
        let mut tmp = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        tmp.write_all(bytes)?;
        if let Some(perms) = existing_perms {
            tmp.set_permissions(perms)?;
        }
        tmp.sync_all()?;
    }

    fs::rename(&tmp_path, target)?;
    guard.disarm();
    Ok(())
}

/// 将已有源文件复制为同目录保留扩展名的临时工作副本并返回 `(临时路径, TempFileGuard)`。
///
/// 适用于音频标签、归档等需先在副本上原地修改并校验后再原子 `rename` 替换的场景。
///
/// # 参数
/// - `source`：源文件路径
/// - `tag`：临时文件标识前缀
///
/// # 返回值
/// - `io::Result<(PathBuf, TempFileGuard)>`：临时副本路径与自动清理守卫
pub fn create_sibling_copy_with_guard(
    source: &Path,
    tag: &str,
) -> io::Result<(PathBuf, TempFileGuard)> {
    let mut src_file = File::open(source)?;
    let perms = src_file.metadata()?.permissions();
    let tmp_path = build_sibling_temp_path(source, tag);
    let guard = TempFileGuard::new(tmp_path.clone());
    {
        let mut dst_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        io::copy(&mut src_file, &mut dst_file)?;
        dst_file.set_permissions(perms)?;
        dst_file.sync_all()?;
    }
    Ok((tmp_path, guard))
}
