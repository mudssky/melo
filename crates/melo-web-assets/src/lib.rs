//! Melo Web UI 编译期内嵌静态资源包。
//!
//! 独立拆分为极简 crate，使前端构建产物更新时仅重编本 crate 并重新链接主程序，
//! 避免触发 `melo` 主 crate 全量重新编译。

use std::borrow::Cow;

use rust_embed::RustEmbed;

/// 编译期默认内嵌的 Web UI 静态资源（由 `build.rs` 绑定至 `apps/web/dist` 或空目录回退）。
#[derive(RustEmbed)]
#[folder = "$MELO_EMBED_WEB_DIR"]
struct EmbeddedWebAssets;

/// 按相对路径读取编译期内嵌的 Web UI 静态资源字节。
///
/// # 参数
/// - `path`：相对于 `apps/web/dist` 的正斜杠路径（例如 `index.html`、`assets/index-xxx.js`）
///
/// # 返回值
/// - `Option<Cow<'static, [u8]>>`：命中时返回静态字节切片，未命中返回 `None`
pub fn get(path: &str) -> Option<Cow<'static, [u8]>> {
    EmbeddedWebAssets::get(path).map(|asset| asset.data)
}

/// 判断编译期内嵌资源是否包含有效的 `index.html` 入口页。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `bool`：存在 `index.html` 时返回 `true`，空目录回退构建时返回 `false`
pub fn has_index() -> bool {
    EmbeddedWebAssets::get("index.html").is_some()
}

/// 返回编译期内嵌前端产物（`index.html`）的构建毫秒时间戳。
///
/// 当构建时未存在 `apps/web/dist/index.html`（空目录回退）时返回 `0`。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `u64`：Unix 纪元毫秒时间戳（空内嵌时为 `0`）
pub fn built_at_epoch_ms() -> u64 {
    env!("MELO_EMBED_WEB_BUILT_AT_MS")
        .parse::<u64>()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_at_matches_embedded_index_presence() {
        if has_index() {
            assert!(built_at_epoch_ms() > 0);
            assert!(get("index.html").is_some());
        } else {
            assert_eq!(built_at_epoch_ms(), 0);
            assert!(get("index.html").is_none());
        }
    }
}
