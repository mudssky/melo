//! 宿主机提供给 `rquickjs` 插件的纯 Rust 加解密（`melo.crypto`）与编解码（`melo.codec`）能力。
//!
//! 设计要点：
//! - 全部使用纯 Rust 实现，零 C/OpenSSL 外部工具依赖
//! - 所有解压与随机输出均强制上限，防止压缩炸弹或内存耗尽
//! - 同时支持标准 3DES（`standard`）与历史音乐歌词格式使用的 LE32 3DES 变体（`qq_qrc`），不在宿主机硬编码任何平台密钥

use std::io::Read;

use aes::{Aes128, Aes192, Aes256};
use base64::Engine as _;
use cbc::cipher::block_padding::{NoPadding, Pkcs7};
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use des::TdesEde3;
use ecb::cipher::KeyInit;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use hmac::{Hmac, Mac};
use md5::Md5;
use serde::Deserialize;
use sha1::Sha1;
use sha2::{Digest, Sha256};

use super::error::{PluginError, PluginResult};

/// 单次 zlib/gzip 解压输出上限（8 MiB，防止压缩炸弹撑爆宿主内存）。
pub const MAX_DECOMPRESS_BYTES: usize = 8 * 1024 * 1024;
/// 单次随机字节生成上限。
pub const MAX_RANDOM_BYTES: usize = 256;

/// `melo.crypto.md5` / `sha1` / `sha256` 请求载荷。
#[derive(Debug, Deserialize)]
struct HashRequest {
    input: String,
    #[serde(default = "default_utf8")]
    input_encoding: String,
}

/// `melo.crypto.hmacSha256` 请求载荷。
#[derive(Debug, Deserialize)]
struct HmacRequest {
    key: String,
    data: String,
    #[serde(default = "default_utf8")]
    key_encoding: String,
    #[serde(default = "default_utf8")]
    data_encoding: String,
    #[serde(default = "default_hex")]
    output_encoding: String,
}

/// `melo.crypto.aesEncrypt` / `aesDecrypt` 请求载荷。
#[derive(Debug, Deserialize)]
struct AesRequest {
    #[serde(default = "default_ecb")]
    mode: String,
    data: String,
    key: String,
    #[serde(default)]
    iv: Option<String>,
    #[serde(default = "default_pkcs7")]
    padding: String,
    #[serde(default)]
    data_encoding: Option<String>,
    #[serde(default = "default_utf8")]
    key_encoding: String,
    #[serde(default = "default_utf8")]
    iv_encoding: String,
    #[serde(default)]
    output_encoding: Option<String>,
}

/// `melo.crypto.des3Decrypt` 请求载荷。
#[derive(Debug, Deserialize)]
struct Des3DecryptRequest {
    data: String,
    key: String,
    #[serde(default)]
    iv: Option<String>,
    #[serde(default = "default_ecb")]
    mode: String,
    #[serde(default = "default_standard")]
    variant: String,
    #[serde(default)]
    padding: Option<String>,
    #[serde(default = "default_hex")]
    data_encoding: String,
    #[serde(default = "default_utf8")]
    key_encoding: String,
    #[serde(default = "default_utf8")]
    iv_encoding: String,
    #[serde(default = "default_base64")]
    output_encoding: String,
}

/// `melo.crypto.randomHex` 请求载荷。
#[derive(Debug, Deserialize)]
struct RandomHexRequest {
    bytes: usize,
}

/// `melo.codec.base64Encode` 请求载荷。
#[derive(Debug, Deserialize)]
struct Base64EncodeRequest {
    input: String,
    #[serde(default = "default_utf8")]
    input_encoding: String,
}

/// `melo.codec.base64Decode` 请求载荷。
#[derive(Debug, Deserialize)]
struct Base64DecodeRequest {
    input: String,
    #[serde(default = "default_utf8")]
    output_encoding: String,
}

/// `melo.codec.zlibInflate` / `gzipDecompress` 请求载荷。
#[derive(Debug, Deserialize)]
struct DecompressRequest {
    input: String,
    #[serde(default = "default_base64")]
    input_encoding: String,
    #[serde(default = "default_utf8")]
    output_encoding: String,
    #[serde(default)]
    raw_deflate: bool,
}

fn default_utf8() -> String {
    "utf8".to_string()
}

fn default_hex() -> String {
    "hex".to_string()
}

fn default_base64() -> String {
    "base64".to_string()
}

fn default_ecb() -> String {
    "ecb".to_string()
}

fn default_pkcs7() -> String {
    "pkcs7".to_string()
}

fn default_standard() -> String {
    "standard".to_string()
}

/// 统一分发 `melo.crypto` 桥接调用。
///
/// # 参数
/// - `op`：操作名（`md5` / `sha1` / `sha256` / `hmacSha256` / `aesEncrypt` / `aesDecrypt` / `des3Decrypt` / `randomHex` / `uuid`）
/// - `payload_json`：JS 侧传入的 JSON 参数串
///
/// # 返回值
/// - `PluginResult<String>`：编码后的结果字符串
pub fn dispatch_crypto_op(op: &str, payload_json: &str) -> PluginResult<String> {
    match op {
        "md5" => {
            let req: HashRequest = serde_json::from_str(payload_json)?;
            let bytes = decode_input(&req.input, &req.input_encoding)?;
            let digest = Md5::digest(&bytes);
            Ok(encode_hex(&digest))
        }
        "sha1" => {
            let req: HashRequest = serde_json::from_str(payload_json)?;
            let bytes = decode_input(&req.input, &req.input_encoding)?;
            let digest = Sha1::digest(&bytes);
            Ok(encode_hex(&digest))
        }
        "sha256" => {
            let req: HashRequest = serde_json::from_str(payload_json)?;
            let bytes = decode_input(&req.input, &req.input_encoding)?;
            let digest = Sha256::digest(&bytes);
            Ok(encode_hex(&digest))
        }
        "hmacSha256" => {
            let req: HmacRequest = serde_json::from_str(payload_json)?;
            let key = decode_input(&req.key, &req.key_encoding)?;
            let data = decode_input(&req.data, &req.data_encoding)?;
            let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&key)
                .map_err(|err| PluginError::Execution(format!("invalid hmac key: {err}")))?;
            mac.update(&data);
            let out = mac.finalize().into_bytes();
            encode_output(&out, &req.output_encoding)
        }
        "aesEncrypt" => {
            let req: AesRequest = serde_json::from_str(payload_json)?;
            aes_encrypt(req)
        }
        "aesDecrypt" => {
            let req: AesRequest = serde_json::from_str(payload_json)?;
            aes_decrypt(req)
        }
        "des3Decrypt" => {
            let req: Des3DecryptRequest = serde_json::from_str(payload_json)?;
            des3_decrypt(req)
        }
        "randomHex" => {
            let req: RandomHexRequest = serde_json::from_str(payload_json)?;
            if req.bytes == 0 || req.bytes > MAX_RANDOM_BYTES {
                return Err(PluginError::Execution(format!(
                    "randomHex bytes must be in 1..={MAX_RANDOM_BYTES}"
                )));
            }
            let mut buf = vec![0u8; req.bytes];
            getrandom::fill(&mut buf)
                .map_err(|err| PluginError::Execution(format!("csprng failed: {err}")))?;
            Ok(encode_hex(&buf))
        }
        "uuid" => Ok(uuid::Uuid::new_v4().to_string()),
        other => Err(PluginError::Execution(format!(
            "unsupported melo.crypto op `{other}`"
        ))),
    }
}

/// 统一分发 `melo.codec` 桥接调用。
///
/// # 参数
/// - `op`：操作名（`base64Encode` / `base64Decode` / `zlibInflate` / `gzipDecompress`）
/// - `payload_json`：JS 侧传入的 JSON 参数串
///
/// # 返回值
/// - `PluginResult<String>`：编码或解压后的字符串结果
pub fn dispatch_codec_op(op: &str, payload_json: &str) -> PluginResult<String> {
    match op {
        "base64Encode" => {
            let req: Base64EncodeRequest = serde_json::from_str(payload_json)?;
            let bytes = decode_input(&req.input, &req.input_encoding)?;
            Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
        }
        "base64Decode" => {
            let req: Base64DecodeRequest = serde_json::from_str(payload_json)?;
            let bytes = decode_base64_flexible(&req.input)?;
            encode_output(&bytes, &req.output_encoding)
        }
        "zlibInflate" => {
            let req: DecompressRequest = serde_json::from_str(payload_json)?;
            let bytes = decode_input(&req.input, &req.input_encoding)?;
            let out = if req.raw_deflate {
                read_decompress_limited(DeflateDecoder::new(bytes.as_slice()))?
            } else {
                read_decompress_limited(ZlibDecoder::new(bytes.as_slice()))?
            };
            encode_output(&out, &req.output_encoding)
        }
        "gzipDecompress" => {
            let req: DecompressRequest = serde_json::from_str(payload_json)?;
            let bytes = decode_input(&req.input, &req.input_encoding)?;
            let out = read_decompress_limited(GzDecoder::new(bytes.as_slice()))?;
            encode_output(&out, &req.output_encoding)
        }
        other => Err(PluginError::Execution(format!(
            "unsupported melo.codec op `{other}`"
        ))),
    }
}

/// 执行 AES-128/192/256 ECB/CBC 加密。
fn aes_encrypt(req: AesRequest) -> PluginResult<String> {
    let data = decode_input(&req.data, req.data_encoding.as_deref().unwrap_or("utf8"))?;
    let key = decode_input(&req.key, &req.key_encoding)?;
    let mode = req.mode.trim().to_ascii_lowercase();
    let pkcs7 = parse_padding_is_pkcs7(&req.padding)?;
    let out_enc = req.output_encoding.as_deref().unwrap_or("hex");

    let encrypted = match mode.as_str() {
        "ecb" => match (key.len(), pkcs7) {
            (16, true) => ecb::Encryptor::<Aes128>::new_from_slice(&key)
                .map_err(cipher_err)?
                .encrypt_padded_vec::<Pkcs7>(&data),
            (24, true) => ecb::Encryptor::<Aes192>::new_from_slice(&key)
                .map_err(cipher_err)?
                .encrypt_padded_vec::<Pkcs7>(&data),
            (32, true) => ecb::Encryptor::<Aes256>::new_from_slice(&key)
                .map_err(cipher_err)?
                .encrypt_padded_vec::<Pkcs7>(&data),
            (16, false) => ecb::Encryptor::<Aes128>::new_from_slice(&key)
                .map_err(cipher_err)?
                .encrypt_padded_vec::<NoPadding>(&data),
            (24, false) => ecb::Encryptor::<Aes192>::new_from_slice(&key)
                .map_err(cipher_err)?
                .encrypt_padded_vec::<NoPadding>(&data),
            (32, false) => ecb::Encryptor::<Aes256>::new_from_slice(&key)
                .map_err(cipher_err)?
                .encrypt_padded_vec::<NoPadding>(&data),
            _ => {
                return Err(PluginError::Execution(format!(
                    "AES key length must be 16, 24, or 32 bytes (got {})",
                    key.len()
                )));
            }
        },
        "cbc" => {
            let iv_raw = req
                .iv
                .as_deref()
                .ok_or_else(|| PluginError::Execution("AES-CBC requires iv".to_string()))?;
            let iv = decode_input(iv_raw, &req.iv_encoding)?;
            if iv.len() != 16 {
                return Err(PluginError::Execution(format!(
                    "AES-CBC iv length must be 16 bytes (got {})",
                    iv.len()
                )));
            }
            match (key.len(), pkcs7) {
                (16, true) => cbc::Encryptor::<Aes128>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .encrypt_padded_vec::<Pkcs7>(&data),
                (24, true) => cbc::Encryptor::<Aes192>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .encrypt_padded_vec::<Pkcs7>(&data),
                (32, true) => cbc::Encryptor::<Aes256>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .encrypt_padded_vec::<Pkcs7>(&data),
                (16, false) => cbc::Encryptor::<Aes128>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .encrypt_padded_vec::<NoPadding>(&data),
                (24, false) => cbc::Encryptor::<Aes192>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .encrypt_padded_vec::<NoPadding>(&data),
                (32, false) => cbc::Encryptor::<Aes256>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .encrypt_padded_vec::<NoPadding>(&data),
                _ => {
                    return Err(PluginError::Execution(format!(
                        "AES key length must be 16, 24, or 32 bytes (got {})",
                        key.len()
                    )));
                }
            }
        }
        other => {
            return Err(PluginError::Execution(format!(
                "unsupported AES mode `{other}` (expected ecb or cbc)"
            )));
        }
    };

    encode_output(&encrypted, out_enc)
}

/// 执行 AES-128/192/256 ECB/CBC 解密。
fn aes_decrypt(req: AesRequest) -> PluginResult<String> {
    let data = decode_input(&req.data, req.data_encoding.as_deref().unwrap_or("base64"))?;
    let key = decode_input(&req.key, &req.key_encoding)?;
    let mode = req.mode.trim().to_ascii_lowercase();
    let pkcs7 = parse_padding_is_pkcs7(&req.padding)?;
    let out_enc = req.output_encoding.as_deref().unwrap_or("utf8");

    let decrypted = match mode.as_str() {
        "ecb" => match (key.len(), pkcs7) {
            (16, true) => ecb::Decryptor::<Aes128>::new_from_slice(&key)
                .map_err(cipher_err)?
                .decrypt_padded_vec::<Pkcs7>(&data)
                .map_err(cipher_err)?,
            (24, true) => ecb::Decryptor::<Aes192>::new_from_slice(&key)
                .map_err(cipher_err)?
                .decrypt_padded_vec::<Pkcs7>(&data)
                .map_err(cipher_err)?,
            (32, true) => ecb::Decryptor::<Aes256>::new_from_slice(&key)
                .map_err(cipher_err)?
                .decrypt_padded_vec::<Pkcs7>(&data)
                .map_err(cipher_err)?,
            (16, false) => ecb::Decryptor::<Aes128>::new_from_slice(&key)
                .map_err(cipher_err)?
                .decrypt_padded_vec::<NoPadding>(&data)
                .map_err(cipher_err)?,
            (24, false) => ecb::Decryptor::<Aes192>::new_from_slice(&key)
                .map_err(cipher_err)?
                .decrypt_padded_vec::<NoPadding>(&data)
                .map_err(cipher_err)?,
            (32, false) => ecb::Decryptor::<Aes256>::new_from_slice(&key)
                .map_err(cipher_err)?
                .decrypt_padded_vec::<NoPadding>(&data)
                .map_err(cipher_err)?,
            _ => {
                return Err(PluginError::Execution(format!(
                    "AES key length must be 16, 24, or 32 bytes (got {})",
                    key.len()
                )));
            }
        },
        "cbc" => {
            let iv_raw = req
                .iv
                .as_deref()
                .ok_or_else(|| PluginError::Execution("AES-CBC requires iv".to_string()))?;
            let iv = decode_input(iv_raw, &req.iv_encoding)?;
            if iv.len() != 16 {
                return Err(PluginError::Execution(format!(
                    "AES-CBC iv length must be 16 bytes (got {})",
                    iv.len()
                )));
            }
            match (key.len(), pkcs7) {
                (16, true) => cbc::Decryptor::<Aes128>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<Pkcs7>(&data)
                    .map_err(cipher_err)?,
                (24, true) => cbc::Decryptor::<Aes192>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<Pkcs7>(&data)
                    .map_err(cipher_err)?,
                (32, true) => cbc::Decryptor::<Aes256>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<Pkcs7>(&data)
                    .map_err(cipher_err)?,
                (16, false) => cbc::Decryptor::<Aes128>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<NoPadding>(&data)
                    .map_err(cipher_err)?,
                (24, false) => cbc::Decryptor::<Aes192>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<NoPadding>(&data)
                    .map_err(cipher_err)?,
                (32, false) => cbc::Decryptor::<Aes256>::new_from_slices(&key, &iv)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<NoPadding>(&data)
                    .map_err(cipher_err)?,
                _ => {
                    return Err(PluginError::Execution(format!(
                        "AES key length must be 16, 24, or 32 bytes (got {})",
                        key.len()
                    )));
                }
            }
        }
        other => {
            return Err(PluginError::Execution(format!(
                "unsupported AES mode `{other}` (expected ecb or cbc)"
            )));
        }
    };

    encode_output(&decrypted, out_enc)
}

/// 执行 3DES（标准 EDE3 或历史 LE32 变体）解密。
fn des3_decrypt(req: Des3DecryptRequest) -> PluginResult<String> {
    let data = decode_input(&req.data, &req.data_encoding)?;
    let key = decode_input(&req.key, &req.key_encoding)?;
    if key.len() != 24 {
        return Err(PluginError::Execution(format!(
            "3DES key length must be 24 bytes (got {})",
            key.len()
        )));
    }
    if data.is_empty() || !data.len().is_multiple_of(8) {
        return Err(PluginError::Execution(
            "3DES ciphertext length must be a positive multiple of 8 bytes".to_string(),
        ));
    }

    let variant = req.variant.trim().to_ascii_lowercase();
    let mode = req.mode.trim().to_ascii_lowercase();

    let decrypted = match variant.as_str() {
        "standard" => {
            let pkcs7 = parse_padding_is_pkcs7(req.padding.as_deref().unwrap_or("pkcs7"))?;
            match (mode.as_str(), pkcs7) {
                ("ecb", true) => ecb::Decryptor::<TdesEde3>::new_from_slice(&key)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<Pkcs7>(&data)
                    .map_err(cipher_err)?,
                ("ecb", false) => ecb::Decryptor::<TdesEde3>::new_from_slice(&key)
                    .map_err(cipher_err)?
                    .decrypt_padded_vec::<NoPadding>(&data)
                    .map_err(cipher_err)?,
                ("cbc", true) => {
                    let iv_raw = req.iv.as_deref().ok_or_else(|| {
                        PluginError::Execution("3DES-CBC requires iv".to_string())
                    })?;
                    let iv = decode_input(iv_raw, &req.iv_encoding)?;
                    if iv.len() != 8 {
                        return Err(PluginError::Execution(format!(
                            "3DES-CBC iv length must be 8 bytes (got {})",
                            iv.len()
                        )));
                    }
                    cbc::Decryptor::<TdesEde3>::new_from_slices(&key, &iv)
                        .map_err(cipher_err)?
                        .decrypt_padded_vec::<Pkcs7>(&data)
                        .map_err(cipher_err)?
                }
                ("cbc", false) => {
                    let iv_raw = req.iv.as_deref().ok_or_else(|| {
                        PluginError::Execution("3DES-CBC requires iv".to_string())
                    })?;
                    let iv = decode_input(iv_raw, &req.iv_encoding)?;
                    if iv.len() != 8 {
                        return Err(PluginError::Execution(format!(
                            "3DES-CBC iv length must be 8 bytes (got {})",
                            iv.len()
                        )));
                    }
                    cbc::Decryptor::<TdesEde3>::new_from_slices(&key, &iv)
                        .map_err(cipher_err)?
                        .decrypt_padded_vec::<NoPadding>(&data)
                        .map_err(cipher_err)?
                }
                (other, _) => {
                    return Err(PluginError::Execution(format!(
                        "unsupported 3DES mode `{other}` (expected ecb or cbc)"
                    )));
                }
            }
        }
        "qq_qrc" | "legacy_ecb_le32" => {
            if mode != "ecb" {
                return Err(PluginError::Execution(
                    "qq_qrc 3DES variant only supports ecb mode".to_string(),
                ));
            }
            let key_arr: [u8; 24] = key
                .try_into()
                .map_err(|_| PluginError::Execution("invalid 3DES key".to_string()))?;
            legacy_le32_tdes_decrypt_ecb(&data, &key_arr)
        }
        other => {
            return Err(PluginError::Execution(format!(
                "unsupported 3DES variant `{other}` (expected standard or qq_qrc)"
            )));
        }
    };

    encode_output(&decrypted, &req.output_encoding)
}

fn parse_padding_is_pkcs7(padding: &str) -> PluginResult<bool> {
    match padding.trim().to_ascii_lowercase().as_str() {
        "pkcs7" | "pkcs5" => Ok(true),
        "none" | "nopadding" => Ok(false),
        other => Err(PluginError::Execution(format!(
            "unsupported padding `{other}` (expected pkcs7 or none)"
        ))),
    }
}

fn cipher_err(err: impl std::fmt::Display) -> PluginError {
    PluginError::Execution(format!("cipher operation failed: {err}"))
}

/// 按声明的输入编码解码字符串为字节数组。
fn decode_input(input: &str, encoding: &str) -> PluginResult<Vec<u8>> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "utf8" | "utf-8" => Ok(input.as_bytes().to_vec()),
        "hex" => decode_hex(input),
        "base64" => decode_base64_flexible(input),
        other => Err(PluginError::Execution(format!(
            "unsupported input encoding `{other}`"
        ))),
    }
}

/// 按声明的输出编码编码字节数组为字符串。
fn encode_output(bytes: &[u8], encoding: &str) -> PluginResult<String> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "utf8" | "utf-8" => Ok(String::from_utf8_lossy(bytes).into_owned()),
        "hex" => Ok(encode_hex(bytes)),
        "base64" => Ok(base64::engine::general_purpose::STANDARD.encode(bytes)),
        other => Err(PluginError::Execution(format!(
            "unsupported output encoding `{other}`"
        ))),
    }
}

/// 宽松解码 Base64（自动忽略空白并兼容缺省 `=` 填充）。
fn decode_base64_flexible(raw: &str) -> PluginResult<Vec<u8>> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(&compact)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&compact))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(&compact))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&compact))
        .map_err(|err| PluginError::Execution(format!("invalid base64 input: {err}")))
}

/// 解码十六进制字符串（忽略空白）。
pub(crate) fn decode_hex(raw: &str) -> PluginResult<Vec<u8>> {
    let compact: Vec<u8> = raw.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !compact.len().is_multiple_of(2) {
        return Err(PluginError::Execution(
            "hex input must have even length".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(compact.len() / 2);
    for pair in compact.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> PluginResult<u8> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(PluginError::Execution("invalid hex character".to_string())),
    }
}

/// 将字节编码为小写十六进制字符串。
pub(crate) fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// 带严格 8 MiB 输出上限的解压读取器（防止压缩炸弹）。
fn read_decompress_limited<R: Read>(mut reader: R) -> PluginResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|err| PluginError::Execution(format!("decompress failed: {err}")))?;
        if n == 0 {
            break;
        }
        if out.len().saturating_add(n) > MAX_DECOMPRESS_BYTES {
            return Err(PluginError::Execution(format!(
                "decompressed output exceeds limit {MAX_DECOMPRESS_BYTES} bytes"
            )));
        }
        out.extend_from_slice(&chunk[..n]);
    }
    Ok(out)
}

// ============================================================================
// 历史 LE32 3DES 变体（兼容逐字 QRC 密文解密，纯算法实现，不含任何密钥）
// ============================================================================

const LEGACY_SBOX: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9,
        1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 15, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10,
        10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

#[inline]
fn le32_bitnum(a: &[u8], b: usize, c: u32) -> u32 {
    let byte = a[(b / 32) * 4 + 3 - (b % 32) / 8];
    (((byte >> (7 - (b % 8))) & 0x01) as u32) << c
}

#[inline]
fn le32_bitnum_intr(a: u32, b: u32, c: u32) -> u8 {
    (((a >> (31 - b)) & 0x01) << c) as u8
}

#[inline]
fn le32_bitnum_intl(a: u32, b: u32, c: u32) -> u32 {
    ((a << b) & 0x8000_0000) >> c
}

#[inline]
fn le32_sbox_bit(a: u8) -> usize {
    ((a & 0x20) | ((a & 0x1f) >> 1) | ((a & 0x01) << 4)) as usize
}

fn legacy_des_key_schedule(key: &[u8], decrypt: bool) -> [[u8; 6]; 16] {
    const SHIFTS: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
    const PERM_C: [usize; 28] = [
        56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2,
        59, 51, 43, 35,
    ];
    const PERM_D: [usize; 28] = [
        62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12,
        4, 27, 19, 11, 3,
    ];
    const COMP: [u32; 48] = [
        13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1, 40,
        51, 30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
    ];

    let mut c = 0u32;
    for (i, &p) in PERM_C.iter().enumerate() {
        c |= le32_bitnum(key, p, (31 - i) as u32);
    }
    let mut d = 0u32;
    for (i, &p) in PERM_D.iter().enumerate() {
        d |= le32_bitnum(key, p, (31 - i) as u32);
    }

    let mut schedule = [[0u8; 6]; 16];
    for (i, &shift) in SHIFTS.iter().enumerate() {
        c = ((c << shift) | (c >> (28 - shift))) & 0xffff_fff0;
        d = ((d << shift) | (d >> (28 - shift))) & 0xffff_fff0;
        let idx = if decrypt { 15 - i } else { i };
        for (j, &bit_pos) in COMP.iter().enumerate().take(24) {
            schedule[idx][j / 8] |= le32_bitnum_intr(c, bit_pos, (7 - (j % 8)) as u32);
        }
        for (j, &bit_pos) in COMP.iter().enumerate().skip(24) {
            schedule[idx][j / 8] |= le32_bitnum_intr(d, bit_pos - 27, (7 - (j % 8)) as u32);
        }
    }
    schedule
}

fn legacy_des_f(state: u32, key: &[u8; 6]) -> u32 {
    let t1 = le32_bitnum_intl(state, 31, 0)
        | ((state & 0xf000_0000) >> 1)
        | le32_bitnum_intl(state, 4, 5)
        | le32_bitnum_intl(state, 3, 6)
        | ((state & 0x0f00_0000) >> 3)
        | le32_bitnum_intl(state, 8, 11)
        | le32_bitnum_intl(state, 7, 12)
        | ((state & 0x00f0_0000) >> 5)
        | le32_bitnum_intl(state, 12, 17)
        | le32_bitnum_intl(state, 11, 18)
        | ((state & 0x000f_0000) >> 7)
        | le32_bitnum_intl(state, 16, 23);

    let t2 = le32_bitnum_intl(state, 15, 0)
        | ((state & 0x0000_f000) << 15)
        | le32_bitnum_intl(state, 20, 5)
        | le32_bitnum_intl(state, 19, 6)
        | ((state & 0x0000_0f00) << 13)
        | le32_bitnum_intl(state, 24, 11)
        | le32_bitnum_intl(state, 23, 12)
        | ((state & 0x0000_00f0) << 11)
        | le32_bitnum_intl(state, 28, 17)
        | le32_bitnum_intl(state, 27, 18)
        | ((state & 0x0000_000f) << 9)
        | le32_bitnum_intl(state, 0, 23);

    let lrg = [
        ((t1 >> 24) as u8) ^ key[0],
        ((t1 >> 16) as u8) ^ key[1],
        ((t1 >> 8) as u8) ^ key[2],
        ((t2 >> 24) as u8) ^ key[3],
        ((t2 >> 16) as u8) ^ key[4],
        ((t2 >> 8) as u8) ^ key[5],
    ];

    let s = ((LEGACY_SBOX[0][le32_sbox_bit(lrg[0] >> 2)] as u32) << 28)
        | ((LEGACY_SBOX[1][le32_sbox_bit(((lrg[0] & 0x03) << 4) | (lrg[1] >> 4))] as u32) << 24)
        | ((LEGACY_SBOX[2][le32_sbox_bit(((lrg[1] & 0x0f) << 2) | (lrg[2] >> 6))] as u32) << 20)
        | ((LEGACY_SBOX[3][le32_sbox_bit(lrg[2] & 0x3f)] as u32) << 16)
        | ((LEGACY_SBOX[4][le32_sbox_bit(lrg[3] >> 2)] as u32) << 12)
        | ((LEGACY_SBOX[5][le32_sbox_bit(((lrg[3] & 0x03) << 4) | (lrg[4] >> 4))] as u32) << 8)
        | ((LEGACY_SBOX[6][le32_sbox_bit(((lrg[4] & 0x0f) << 2) | (lrg[5] >> 6))] as u32) << 4)
        | (LEGACY_SBOX[7][le32_sbox_bit(lrg[5] & 0x3f)] as u32);

    le32_bitnum_intl(s, 15, 0)
        | le32_bitnum_intl(s, 6, 1)
        | le32_bitnum_intl(s, 19, 2)
        | le32_bitnum_intl(s, 20, 3)
        | le32_bitnum_intl(s, 28, 4)
        | le32_bitnum_intl(s, 11, 5)
        | le32_bitnum_intl(s, 27, 6)
        | le32_bitnum_intl(s, 16, 7)
        | le32_bitnum_intl(s, 0, 8)
        | le32_bitnum_intl(s, 14, 9)
        | le32_bitnum_intl(s, 22, 10)
        | le32_bitnum_intl(s, 25, 11)
        | le32_bitnum_intl(s, 4, 12)
        | le32_bitnum_intl(s, 17, 13)
        | le32_bitnum_intl(s, 30, 14)
        | le32_bitnum_intl(s, 9, 15)
        | le32_bitnum_intl(s, 1, 16)
        | le32_bitnum_intl(s, 7, 17)
        | le32_bitnum_intl(s, 23, 18)
        | le32_bitnum_intl(s, 13, 19)
        | le32_bitnum_intl(s, 31, 20)
        | le32_bitnum_intl(s, 26, 21)
        | le32_bitnum_intl(s, 2, 22)
        | le32_bitnum_intl(s, 8, 23)
        | le32_bitnum_intl(s, 18, 24)
        | le32_bitnum_intl(s, 12, 25)
        | le32_bitnum_intl(s, 29, 26)
        | le32_bitnum_intl(s, 5, 27)
        | le32_bitnum_intl(s, 21, 28)
        | le32_bitnum_intl(s, 10, 29)
        | le32_bitnum_intl(s, 3, 30)
        | le32_bitnum_intl(s, 24, 31)
}

fn legacy_des_crypt_block(input: &[u8; 8], schedule: &[[u8; 6]; 16]) -> [u8; 8] {
    let mut s0 = le32_bitnum(input, 57, 31)
        | le32_bitnum(input, 49, 30)
        | le32_bitnum(input, 41, 29)
        | le32_bitnum(input, 33, 28)
        | le32_bitnum(input, 25, 27)
        | le32_bitnum(input, 17, 26)
        | le32_bitnum(input, 9, 25)
        | le32_bitnum(input, 1, 24)
        | le32_bitnum(input, 59, 23)
        | le32_bitnum(input, 51, 22)
        | le32_bitnum(input, 43, 21)
        | le32_bitnum(input, 35, 20)
        | le32_bitnum(input, 27, 19)
        | le32_bitnum(input, 19, 18)
        | le32_bitnum(input, 11, 17)
        | le32_bitnum(input, 3, 16)
        | le32_bitnum(input, 61, 15)
        | le32_bitnum(input, 53, 14)
        | le32_bitnum(input, 45, 13)
        | le32_bitnum(input, 37, 12)
        | le32_bitnum(input, 29, 11)
        | le32_bitnum(input, 21, 10)
        | le32_bitnum(input, 13, 9)
        | le32_bitnum(input, 5, 8)
        | le32_bitnum(input, 63, 7)
        | le32_bitnum(input, 55, 6)
        | le32_bitnum(input, 47, 5)
        | le32_bitnum(input, 39, 4)
        | le32_bitnum(input, 31, 3)
        | le32_bitnum(input, 23, 2)
        | le32_bitnum(input, 15, 1)
        | le32_bitnum(input, 7, 0);

    let mut s1 = le32_bitnum(input, 56, 31)
        | le32_bitnum(input, 48, 30)
        | le32_bitnum(input, 40, 29)
        | le32_bitnum(input, 32, 28)
        | le32_bitnum(input, 24, 27)
        | le32_bitnum(input, 16, 26)
        | le32_bitnum(input, 8, 25)
        | le32_bitnum(input, 0, 24)
        | le32_bitnum(input, 58, 23)
        | le32_bitnum(input, 50, 22)
        | le32_bitnum(input, 42, 21)
        | le32_bitnum(input, 34, 20)
        | le32_bitnum(input, 26, 19)
        | le32_bitnum(input, 18, 18)
        | le32_bitnum(input, 10, 17)
        | le32_bitnum(input, 2, 16)
        | le32_bitnum(input, 60, 15)
        | le32_bitnum(input, 52, 14)
        | le32_bitnum(input, 44, 13)
        | le32_bitnum(input, 36, 12)
        | le32_bitnum(input, 28, 11)
        | le32_bitnum(input, 20, 10)
        | le32_bitnum(input, 12, 9)
        | le32_bitnum(input, 4, 8)
        | le32_bitnum(input, 62, 7)
        | le32_bitnum(input, 54, 6)
        | le32_bitnum(input, 46, 5)
        | le32_bitnum(input, 38, 4)
        | le32_bitnum(input, 30, 3)
        | le32_bitnum(input, 22, 2)
        | le32_bitnum(input, 14, 1)
        | le32_bitnum(input, 6, 0);

    for round_key in schedule.iter().take(15) {
        let t = s1;
        s1 = legacy_des_f(s1, round_key) ^ s0;
        s0 = t;
    }
    s0 ^= legacy_des_f(s1, &schedule[15]);

    let inv_byte = |bit: u32| -> u8 {
        le32_bitnum_intr(s1, bit, 7)
            | le32_bitnum_intr(s0, bit, 6)
            | le32_bitnum_intr(s1, bit + 8, 5)
            | le32_bitnum_intr(s0, bit + 8, 4)
            | le32_bitnum_intr(s1, bit + 16, 3)
            | le32_bitnum_intr(s0, bit + 16, 2)
            | le32_bitnum_intr(s1, bit + 24, 1)
            | le32_bitnum_intr(s0, bit + 24, 0)
    };

    [
        inv_byte(4),
        inv_byte(5),
        inv_byte(6),
        inv_byte(7),
        inv_byte(0),
        inv_byte(1),
        inv_byte(2),
        inv_byte(3),
    ]
}

fn legacy_le32_tdes_decrypt_ecb(data: &[u8], key: &[u8; 24]) -> Vec<u8> {
    let k0 = legacy_des_key_schedule(&key[16..24], true);
    let k1 = legacy_des_key_schedule(&key[8..16], false);
    let k2 = legacy_des_key_schedule(&key[0..8], true);

    let mut out = Vec::with_capacity(data.len());
    for block in data.as_chunks::<8>().0 {
        let b1 = legacy_des_crypt_block(block, &k0);
        let b2 = legacy_des_crypt_block(&b1, &k1);
        let b3 = legacy_des_crypt_block(&b2, &k2);
        out.extend_from_slice(&b3);
    }
    out
}

#[cfg(test)]
pub(crate) fn legacy_le32_tdes_encrypt_ecb_for_test(data: &[u8], key: &[u8; 24]) -> Vec<u8> {
    let k0 = legacy_des_key_schedule(&key[0..8], false);
    let k1 = legacy_des_key_schedule(&key[8..16], true);
    let k2 = legacy_des_key_schedule(&key[16..24], false);

    let mut out = Vec::with_capacity(data.len());
    for block in data.as_chunks::<8>().0 {
        let b1 = legacy_des_crypt_block(block, &k0);
        let b2 = legacy_des_crypt_block(&b1, &k1);
        let b3 = legacy_des_crypt_block(&b2, &k2);
        out.extend_from_slice(&b3);
    }
    out
}

#[cfg(test)]
mod tests;
