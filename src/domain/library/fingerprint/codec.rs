//! Chromaprint 原始指纹与压缩 Base64 编解码及音频文件声学指纹计算。

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};

use crate::core::error::{MeloError, MeloResult};
use crate::domain::player::audio_engine::decoder::SymphoniaTrackDecoder;

use super::types::{ComputedFingerprint, MAX_FINGERPRINT_SECONDS};

/// 将原始 `u32` 子指纹数组编码为小端字节数组（用于 SQLite BLOB 紧凑持久化）。
///
/// # 参数
/// - `subfingerprints`：Chromaprint 原始 32-bit 子指纹切片
///
/// # 返回值
/// - `Vec<u8>`：小端字节序列（长度为 `subfingerprints.len() * 4`）
pub fn encode_raw_fingerprint(subfingerprints: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(subfingerprints.len() * 4);
    for &item in subfingerprints {
        bytes.extend_from_slice(&item.to_le_bytes());
    }
    bytes
}

/// 将 SQLite BLOB 中存储的小端字节数组还原为 `u32` 子指纹数组。
///
/// # 参数
/// - `bytes`：数据库读取出的原始字节
///
/// # 返回值
/// - `Vec<u32>`：还原后的 32-bit 子指纹数组
pub fn decode_raw_fingerprint(bytes: &[u8]) -> Vec<u32> {
    let (chunks, _) = bytes.as_chunks::<4>();
    chunks
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect()
}

/// 将 `u32` 子指纹数组压缩为 AcoustID 兼容的 URL-safe base64 字符串。
///
/// # 参数
/// - `subfingerprints`：Chromaprint 原始子指纹数组
///
/// # 返回值
/// - `String`：AcoustID 兼容压缩指纹字符串
pub fn compress_chromaprint_base64(subfingerprints: &[u32]) -> String {
    let config = Configuration::preset_test2();
    let compressed = FingerprintCompressor::from(&config).compress(subfingerprints);
    URL_SAFE_NO_PAD.encode(compressed)
}

/// 解压 AcoustID 兼容 base64 压缩指纹字符串（支持 URL-safe 与标准 base64、有无填充），
/// 以便音频标签中原本携带的 `ACOUSTID_FINGERPRINT` 无需解码即可直接参与本地跨格式查重。
///
/// Chromaprint 压缩格式结构：
/// - 4 字节头：`[algorithm_id, size_hi, size_mid, size_lo]`；
/// - 3-bit packed `normal_bits`（每组以 `0` 结束一个子指纹的差分置位偏移，`7` 表示需要从 `exceptional_bits` 读取扩展偏移）；
/// - 5-bit packed `exceptional_bits`（紧随 `normal_bits` 字节边界之后）。
///
/// # 参数
/// - `encoded`：base64 编码的 Chromaprint 指纹字符串
///
/// # 返回值
/// - `Option<(u8, Vec<u32>)>`：解析成功返回 `(algorithm_version, raw_subfingerprints)`，非法数据返回 `None`
pub fn decompress_chromaprint_base64(encoded: &str) -> Option<(u8, Vec<u32>)> {
    let trimmed = encoded.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(trimmed)
        .or_else(|_| URL_SAFE.decode(trimmed))
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
        .or_else(|_| STANDARD.decode(trimmed))
        .ok()?;
    decompress_chromaprint_bytes(&bytes)
}

/// 解压原始 Chromaprint 压缩字节流为 `(algorithm_version, Vec<u32>)`。
///
/// # 参数
/// - `bytes`：Chromaprint 压缩字节流
///
/// # 返回值
/// - `Option<(u8, Vec<u32>)>`：算法版本与还原后的 `u32` 子指纹数组
pub(crate) fn decompress_chromaprint_bytes(bytes: &[u8]) -> Option<(u8, Vec<u32>)> {
    if bytes.len() < 4 {
        return None;
    }
    let algorithm_id = bytes[0];
    let size = ((bytes[1] as usize) << 16) | ((bytes[2] as usize) << 8) | (bytes[3] as usize);
    if size == 0 || size > 100_000 {
        return None;
    }

    let payload = &bytes[4..];
    let mut normal_reader = PackedBitReader::new(payload, 3);
    let mut normal_values = Vec::with_capacity(size * 6);
    let mut found_items = 0usize;
    let mut exceptional_count = 0usize;

    while found_items < size {
        let val = normal_reader.read_next()?;
        normal_values.push(val);
        if val == 0 {
            found_items += 1;
        } else if val == 7 {
            exceptional_count += 1;
        }
    }

    let normal_bytes_consumed = (normal_values.len() * 3).div_ceil(8);
    if normal_bytes_consumed > payload.len() {
        return None;
    }

    let mut exceptional_reader = PackedBitReader::new(&payload[normal_bytes_consumed..], 5);
    let mut exceptional_values = Vec::with_capacity(exceptional_count);
    for _ in 0..exceptional_count {
        exceptional_values.push(exceptional_reader.read_next()?);
    }

    let mut out = Vec::with_capacity(size);
    let mut prev_subfp: u32 = 0;
    let mut cur_xor: u32 = 0;
    let mut last_bit_pos: u8 = 0;
    let mut exc_idx = 0usize;

    for val in normal_values {
        if val == 0 {
            let subfp = prev_subfp ^ cur_xor;
            out.push(subfp);
            prev_subfp = subfp;
            cur_xor = 0;
            last_bit_pos = 0;
            continue;
        }

        let delta = if val == 7 {
            let extra = *exceptional_values.get(exc_idx)?;
            exc_idx += 1;
            7u8.checked_add(extra)?
        } else {
            val
        };
        let bit_pos = last_bit_pos.checked_add(delta)?;
        if bit_pos == 0 || bit_pos > 32 {
            return None;
        }
        cur_xor |= 1u32 << (bit_pos - 1);
        last_bit_pos = bit_pos;
    }

    if out.len() != size {
        return None;
    }
    // algorithm_id 在 Chromaprint 协议中为 0-based（Algorithm2 => id=1）
    Some((algorithm_id.saturating_add(1), out))
}

/// 低位优先（LSB-first）按固定 bit 宽读取 Chromaprint 打包整数流的轻量读取器。
struct PackedBitReader<'a> {
    bytes: &'a [u8],
    bits: usize,
    bit_offset: usize,
}

impl<'a> PackedBitReader<'a> {
    fn new(bytes: &'a [u8], bits: usize) -> Self {
        Self {
            bytes,
            bits,
            bit_offset: 0,
        }
    }

    fn read_next(&mut self) -> Option<u8> {
        let total_bits = self.bytes.len() * 8;
        if self.bit_offset + self.bits > total_bits {
            return None;
        }
        let mut value = 0u8;
        for i in 0..self.bits {
            let pos = self.bit_offset + i;
            let byte = self.bytes[pos / 8];
            let bit = (byte >> (pos % 8)) & 1;
            value |= bit << i;
        }
        self.bit_offset += self.bits;
        Some(value)
    }
}

/// 使用纯 Rust `symphonia` 解码器 + `rusty-chromaprint` 计算本地音频文件的 Chromaprint 声学指纹。
///
/// 约束：
/// - 严格只读打开音频文件，绝不修改原文件；
/// - 仅解码前 120 秒音频（AcoustID 标准窗口），兼顾识别精度与大曲库批算速度；
/// - 自动兼容 FLAC / ALAC / AAC / MP3 / OGG / WAV / AIFF 等所有 `symphonia` 支持格式。
///
/// # 参数
/// - `path`：本地音频文件路径
///
/// # 返回值
/// - `MeloResult<ComputedFingerprint>`：计算完成的声学指纹（含原始数组与 AcoustID 压缩字符串）
pub fn compute_chromaprint_from_path(path: &Path) -> MeloResult<ComputedFingerprint> {
    let mut decoder = SymphoniaTrackDecoder::open(path)?;
    let spec = decoder.spec().clone();
    if spec.sample_rate == 0 || spec.channels == 0 {
        return Err(MeloError::Message(
            "invalid_audio_stream_spec_for_fingerprint".to_string(),
        ));
    }

    let config = Configuration::preset_test2();
    let mut fingerprinter = Fingerprinter::new(&config);
    fingerprinter
        .start(spec.sample_rate, u32::from(spec.channels))
        .map_err(|err| MeloError::Message(format!("chromaprint_start_failed: {err}")))?;

    let max_frames = (MAX_FINGERPRINT_SECONDS * f64::from(spec.sample_rate)) as u64;
    let channels = usize::from(spec.channels);
    let mut frames_fed: u64 = 0;
    let mut pcm_i16 = Vec::with_capacity(4096 * channels);

    while frames_fed < max_frames {
        let Some(packet_f32) = decoder.next_pcm_packet()? else {
            break;
        };
        if packet_f32.is_empty() {
            continue;
        }
        let packet_frames = (packet_f32.len() / channels) as u64;
        let remaining_frames = max_frames.saturating_sub(frames_fed);
        let take_frames = packet_frames.min(remaining_frames);
        let take_samples = (take_frames as usize) * channels;

        pcm_i16.clear();
        pcm_i16.extend(packet_f32[..take_samples].iter().map(|&sample| {
            let clamped = sample.clamp(-1.0, 1.0);
            (clamped * 32767.0).round() as i16
        }));

        fingerprinter.consume(&pcm_i16);
        frames_fed = frames_fed.saturating_add(take_frames);
    }

    fingerprinter.finish();
    let raw = fingerprinter.fingerprint().to_vec();
    if raw.is_empty() {
        return Err(MeloError::Message(
            "audio_too_short_for_chromaprint".to_string(),
        ));
    }

    let compressed_base64 = compress_chromaprint_base64(&raw);
    let computed_duration = frames_fed as f64 / f64::from(spec.sample_rate);
    let duration_seconds = spec
        .duration_seconds
        .filter(|d| *d > 0.0)
        .unwrap_or(computed_duration);

    Ok(ComputedFingerprint {
        raw_subfingerprints: raw,
        compressed_base64,
        duration_seconds,
        algorithm_version: config.id().saturating_add(1),
    })
}
