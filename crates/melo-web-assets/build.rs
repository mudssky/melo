//! 为独立内嵌资源 crate 解析 Web UI 静态产物目录并记录构建时间戳。
//!
//! - 当仓库内已构建 `apps/web/dist/index.html` 时，将其内嵌并写入 `index.html` 的毫秒时间戳；
//! - 首次裸克隆未先跑 `pnpm web:build` 时，回退到 `OUT_DIR/empty-web-dist` 空目录且时间戳记为 `0`，
//!   保证 `cargo check` / `cargo test` 始终零障碍通过；
//! - 仅本轻量 crate 监听 `apps/web/dist`，前端重建时主 crate `melo` 无需重新编译。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 读取文件修改时间的 Unix 毫秒时间戳。
fn file_mtime_epoch_ms(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let duration = modified.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(duration.as_millis()).ok()
}

/// 读取当前系统时间的 Unix 毫秒时间戳（兜底）。
fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn main() {
    println!("cargo:rerun-if-changed=../../apps/web/dist");
    println!("cargo:rerun-if-changed=../../apps/web/dist/index.html");
    println!("cargo:rerun-if-changed=../../apps/web/dist/assets");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let web_dist = manifest_dir
        .join("..")
        .join("..")
        .join("apps")
        .join("web")
        .join("dist");
    let index_html = web_dist.join("index.html");

    let (embed_dir, built_at_ms) = if index_html.is_file() {
        let mtime_ms = file_mtime_epoch_ms(&index_html).unwrap_or_else(now_epoch_ms);
        (web_dist, mtime_ms)
    } else {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let fallback = out_dir.join("empty-web-dist");
        let _ = fs::create_dir_all(&fallback);
        (fallback, 0)
    };

    println!("cargo:rustc-env=MELO_EMBED_WEB_DIR={}", embed_dir.display());
    println!("cargo:rustc-env=MELO_EMBED_WEB_BUILT_AT_MS={built_at_ms}");
}
