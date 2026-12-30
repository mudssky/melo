//! 声明 SQLite 迁移脚本变更触发重新编译。
//!
//! Web UI 静态产物内嵌已拆入独立轻量 crate `crates/melo-web-assets`，
//! 避免前端重建时触发主 crate 全量重编。

fn main() {
    println!("cargo:rerun-if-changed=migrations/sqlite");
}
