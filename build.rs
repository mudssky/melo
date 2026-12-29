//! 为 `rust-embed` 解析 Web UI 静态产物目录。
//!
//! - 当仓库内已构建 `apps/web/dist/index.html` 时，将其内嵌进单二进制；
//! - 首次裸克隆未先跑 `pnpm web:build` 时，回退到 `OUT_DIR/empty-web-dist` 空目录，
//!   保证 `cargo check` / `cargo test` 始终零障碍通过。

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=migrations/sqlite");
    println!("cargo:rerun-if-changed=apps/web/dist");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let web_dist = manifest_dir.join("apps").join("web").join("dist");

    let embed_dir = if web_dist.join("index.html").is_file() {
        web_dist
    } else {
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
        let fallback = out_dir.join("empty-web-dist");
        let _ = fs::create_dir_all(&fallback);
        fallback
    };

    println!("cargo:rustc-env=MELO_EMBED_WEB_DIR={}", embed_dir.display());
}
