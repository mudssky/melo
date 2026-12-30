//! 转码磁盘缓存有效性校验、访问时间刷新与受控 LRU 淘汰逻辑。

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::scheduler::TranscoderInner;

/// 检查目标缓存文件是否存在且非空。
pub(super) async fn is_valid_cached_file(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

/// 命中缓存时尽力刷新修改时间，供 LRU 淘汰判断最近使用顺序。
pub(super) fn touch_cache_mtime(path: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// 判断文件名是否属于本引擎管理的受控转码缓存文件（支持 `.ogg`/`.mp3`/`.m4a`，防止误删无关文件）。
pub(super) fn is_managed_cache_file(file_name: &str) -> bool {
    let Some(rest) = file_name.strip_prefix('s') else {
        return false;
    };
    let Some(stem) = rest
        .strip_suffix(".ogg")
        .or_else(|| rest.strip_suffix(".mp3"))
        .or_else(|| rest.strip_suffix(".m4a"))
    else {
        return false;
    };
    let parts: Vec<&str> = stem.split('-').collect();
    if parts.len() != 4 {
        return false;
    }
    parts[0].parse::<i64>().is_ok()
        && parts[1].parse::<u64>().is_ok()
        && parts[2].parse::<u64>().is_ok()
        && matches!(parts[3], "high" | "balanced" | "saver")
}

/// 当转码缓存目录总占用超过上限时，按修改时间由旧到新淘汰受控缓存文件。
pub(super) async fn evict_lru_if_needed(inner: &TranscoderInner, keep_path: &Path) {
    if inner.max_bytes == 0 {
        return;
    }
    let Ok(_guard) = inner.evict_lock.try_lock() else {
        return;
    };
    let cache_dir = inner.cache_dir.clone();
    let max_bytes = inner.max_bytes;
    let keep = keep_path.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        evict_lru_dir_sync(&cache_dir, max_bytes, &keep);
    })
    .await;
}

/// 同步扫描缓存目录并按 mtime 升序淘汰超限的受控缓存文件。
fn evict_lru_dir_sync(cache_dir: &Path, max_bytes: u64, keep_path: &Path) {
    let Ok(read_dir) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in read_dir.flatten() {
        let path = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !is_managed_cache_file(&name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        entries.push((path, len, modified));
    }

    if total_bytes <= max_bytes {
        return;
    }

    entries.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in entries {
        if total_bytes <= max_bytes {
            break;
        }
        if path == keep_path {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}
