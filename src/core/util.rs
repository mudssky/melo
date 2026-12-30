//! 跨模块复用的轻量基础工具集（哈希、RFC 3986 百分号编码、RFC3339 时间戳、图片格式嗅探与 serde 默认值）。

use std::fmt::Write as _;

use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Serde 默认布尔 `true` 辅助函数，统一替换各业务模块重复定义的局部 `default_true`。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `bool`：固定返回 `true`
pub const fn default_true() -> bool {
    true
}

/// 计算字节切片的小写十六进制 SHA-256 摘要（零中间临时字符串分配）。
///
/// # 参数
/// - `bytes`：待计算摘要的原始字节
///
/// # 返回值
/// - `String`：64 字符小写十六进制摘要
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// 按 RFC 3986 对 URL 路径段或查询值执行百分号编码（保留未保留字符 `A-Za-z0-9-_.~`）。
///
/// # 参数
/// - `raw`：原始 UTF-8 文本
///
/// # 返回值
/// - `String`：百分号编码后的 ASCII 字符串
pub fn percent_encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

/// 返回当前 UTC 时间的 RFC3339 字符串，格式化异常时回退为 Unix 秒时间戳。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `String`：RFC3339 时间戳字符串
pub fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| OffsetDateTime::now_utc().unix_timestamp().to_string())
}

/// 通过 `image::guess_format` 嗅探常见图片真实 MIME 与推荐扩展名（优先魔数，缺失时可回退 `mime_hint`）。
///
/// # 参数
/// - `bytes`：图片原始字节
/// - `mime_hint`：可选外部 MIME 提示（仅在魔数无法识别时作为兜底）
///
/// # 返回值
/// - `Option<(&'static str, &'static str)>`：`(规范 MIME, 无点扩展名)`
pub fn sniff_image_mime_and_ext(
    bytes: &[u8],
    mime_hint: Option<&str>,
) -> Option<(&'static str, &'static str)> {
    if let Ok(format) = image::guess_format(bytes) {
        let pair = match format {
            image::ImageFormat::Jpeg => Some(("image/jpeg", "jpg")),
            image::ImageFormat::Png => Some(("image/png", "png")),
            image::ImageFormat::WebP => Some(("image/webp", "webp")),
            image::ImageFormat::Gif => Some(("image/gif", "gif")),
            image::ImageFormat::Bmp => Some(("image/bmp", "bmp")),
            _ => None,
        };
        if pair.is_some() {
            return pair;
        }
    }
    if bytes.starts_with(b"BM") {
        return Some(("image/bmp", "bmp"));
    }
    if let Some(hint) = mime_hint.map(|s| s.trim().to_ascii_lowercase()) {
        return match hint.as_str() {
            "image/jpeg" | "image/jpg" => Some(("image/jpeg", "jpg")),
            "image/png" => Some(("image/png", "png")),
            "image/webp" => Some(("image/webp", "webp")),
            "image/gif" => Some(("image/gif", "gif")),
            "image/bmp" => Some(("image/bmp", "bmp")),
            _ => None,
        };
    }
    None
}

/// 将已知图片 MIME 映射为推荐无点扩展名，未知类型返回 `"bin"`。
///
/// # 参数
/// - `mime`：图片 MIME 字符串
///
/// # 返回值
/// - `&'static str`：无点扩展名
pub fn image_extension_for_mime(mime: &str) -> &'static str {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "bin",
    }
}

#[cfg(test)]
mod tests;
