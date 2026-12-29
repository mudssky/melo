use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::core::error::{MeloError, MeloResult};

#[cfg(test)]
mod tests;

/// 音频本体抽样窗口尺寸（64 KiB，最多读取头/中/尾共 192 KiB，单曲 < 0.3 ms）。
const SAMPLE_WINDOW_BYTES: u64 = 64 * 1024;

/// 计算跳过常见标签头/尾的音频本体快速指纹，用于在挪目录、重命名或修改内嵌标签/歌词/封面后稳定识别同一首音频。
///
/// 策略：
/// 1. **FLAC 极速路径**：读取 `STREAMINFO` 块自带的 16 字节非零 PCM MD5（`flac-md5:<32hex>`），
///    仅读取文件头几十字节，对标签/封面/歌词修改与目录搬迁 100% 免疫；
/// 2. **通用音频体抽样哈希（`sample-sha256:<32hex>`）**：跳过 ID3v2/ID3v1/APEv2、FLAC 元数据块
///    或定位 MP4/M4A `mdat` 载荷区，对有效音频字节长度及头/中/尾各 64 KiB 计算 SHA-256。
///
/// # 参数
/// - `path`：音频文件路径（只读打开，严禁修改原文件）
///
/// # 返回值
/// - `MeloResult<String>`：稳定音频体指纹字符串
pub fn compute_audio_hash(path: &Path) -> MeloResult<String> {
    let mut file = crate::domain::library::assets::safe_file(path)?;
    compute_audio_hash_from_reader(&mut file)
}

/// 对已打开的可随机访问只读流计算音频体指纹（便于单测与复用）。
///
/// # 参数
/// - `reader`：支持 `Read + Seek` 的音频字节流
///
/// # 返回值
/// - `MeloResult<String>`：稳定音频体指纹字符串
pub(crate) fn compute_audio_hash_from_reader<R: Read + Seek>(reader: &mut R) -> MeloResult<String> {
    let file_len = reader
        .seek(SeekFrom::End(0))
        .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
    if file_len == 0 {
        return Ok("sample-sha256:empty".to_string());
    }

    // 1. 跳过文件起始可能存在的 ID3v2 标签头（兼容 MP3、ID3-prefixed FLAC 等）
    let after_id3v2 = skip_leading_id3v2(reader, file_len)?;

    // 2. 尝试 FLAC 极速路径（优先读取 STREAMINFO 内置 PCM MD5，零 MD5 时定位音频帧起点）
    if let Some(flac_probe) = probe_flac(reader, after_id3v2, file_len)? {
        if let Some(md5_hex) = flac_probe.streaminfo_md5_hex {
            return Ok(format!("flac-md5:{md5_hex}"));
        }
        return hash_audio_range(reader, flac_probe.audio_start, file_len);
    }

    // 3. 尝试 MP4/M4A `mdat` 载荷区间（跳过 `moov/udta/meta` 标签与封面块）
    if after_id3v2 == 0
        && let Some((mdat_start, mdat_end)) = probe_mp4_mdat_range(reader, file_len)?
        && mdat_end > mdat_start
    {
        return hash_audio_range(reader, mdat_start, mdat_end);
    }

    // 4. 其余格式（MP3 / OGG / Opus / WAV / AIFF / APE / WV 等）：剥离尾部 ID3v1 / APEv2 后抽样哈希
    let data_end = strip_trailing_tags(reader, after_id3v2, file_len)?;
    let (start, end) = if data_end > after_id3v2 {
        (after_id3v2, data_end)
    } else {
        (0, file_len)
    };
    hash_audio_range(reader, start, end)
}

/// 跳过文件头部连续的 ID3v2 标签（支持多段堆叠与可选 10 字节 footer）。
fn skip_leading_id3v2<R: Read + Seek>(reader: &mut R, file_len: u64) -> MeloResult<u64> {
    let mut pos = 0u64;
    // 最多连续跳过 4 个堆叠 ID3v2 头，防止异常文件死循环
    for _ in 0..4 {
        if pos + 10 > file_len {
            break;
        }
        reader
            .seek(SeekFrom::Start(pos))
            .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
        let mut hdr = [0u8; 10];
        if reader.read_exact(&mut hdr).is_err() {
            break;
        }
        if &hdr[0..3] != b"ID3" {
            break;
        }
        // syncsafe 整数每字节最高位必须为 0
        if hdr[6..10].iter().any(|b| b & 0x80 != 0) {
            break;
        }
        let body_len = (u64::from(hdr[6]) << 21)
            | (u64::from(hdr[7]) << 14)
            | (u64::from(hdr[8]) << 7)
            | u64::from(hdr[9]);
        let has_footer = (hdr[5] & 0x10) != 0;
        let total = 10u64
            .saturating_add(body_len)
            .saturating_add(if has_footer { 10 } else { 0 });
        if pos.saturating_add(total) > file_len {
            break;
        }
        pos = pos.saturating_add(total);
    }
    Ok(pos)
}

struct FlacProbe {
    streaminfo_md5_hex: Option<String>,
    audio_start: u64,
}

/// 探测 FLAC 容器：若 `STREAMINFO` 带有效非零 PCM MD5 则直接返回；否则遍历元数据块定位音频帧起点。
fn probe_flac<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    file_len: u64,
) -> MeloResult<Option<FlacProbe>> {
    if start + 4 > file_len {
        return Ok(None);
    }
    reader
        .seek(SeekFrom::Start(start))
        .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
    let mut magic = [0u8; 4];
    if reader.read_exact(&mut magic).is_err() || &magic != b"fLaC" {
        return Ok(None);
    }

    let mut pos = start + 4;
    let mut streaminfo_md5_hex = None;

    // 遍历 FLAC 元数据块，直到遇到 is_last 标记（最多 256 个块以防畸形文件）
    for _ in 0..256 {
        if pos + 4 > file_len {
            break;
        }
        reader
            .seek(SeekFrom::Start(pos))
            .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
        let mut block_hdr = [0u8; 4];
        if reader.read_exact(&mut block_hdr).is_err() {
            break;
        }
        let is_last = (block_hdr[0] & 0x80) != 0;
        let block_type = block_hdr[0] & 0x7F;
        let block_len = (u64::from(block_hdr[1]) << 16)
            | (u64::from(block_hdr[2]) << 8)
            | u64::from(block_hdr[3]);
        let body_start = pos + 4;
        let next_pos = body_start.saturating_add(block_len);
        if next_pos > file_len {
            break;
        }

        // STREAMINFO 块类型为 0，固定 34 字节，其中 [18..34] 为 16 字节未压缩 PCM MD5。
        if block_type == 0 && block_len == 34 && streaminfo_md5_hex.is_none() {
            let mut info = [0u8; 34];
            if reader.read_exact(&mut info).is_ok() {
                let md5 = &info[18..34];
                if md5.iter().any(|&b| b != 0) {
                    streaminfo_md5_hex = Some(encode_lower_hex(md5));
                    return Ok(Some(FlacProbe {
                        streaminfo_md5_hex,
                        audio_start: next_pos,
                    }));
                }
            }
        }

        pos = next_pos;
        if is_last {
            break;
        }
    }

    Ok(Some(FlacProbe {
        streaminfo_md5_hex,
        audio_start: if pos < file_len { pos } else { start },
    }))
}

/// 扫描 ISO BMFF（MP4 / M4A）顶层 box，定位最大 `mdat` 媒体数据载荷区间以忽略 `moov` 标签变动。
fn probe_mp4_mdat_range<R: Read + Seek>(
    reader: &mut R,
    file_len: u64,
) -> MeloResult<Option<(u64, u64)>> {
    if file_len < 12 {
        return Ok(None);
    }
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
    let mut head = [0u8; 12];
    if reader.read_exact(&mut head).is_err() || &head[4..8] != b"ftyp" {
        return Ok(None);
    }

    let mut pos = 0u64;
    let mut best_mdat: Option<(u64, u64)> = None;
    for _ in 0..128 {
        if pos + 8 > file_len {
            break;
        }
        reader
            .seek(SeekFrom::Start(pos))
            .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
        let mut box_hdr = [0u8; 8];
        if reader.read_exact(&mut box_hdr).is_err() {
            break;
        }
        let size32 = u32::from_be_bytes([box_hdr[0], box_hdr[1], box_hdr[2], box_hdr[3]]);
        let box_type = &box_hdr[4..8];
        let (box_size, header_len) = if size32 == 0 {
            (file_len - pos, 8u64)
        } else if size32 == 1 {
            if pos + 16 > file_len {
                break;
            }
            let mut ext = [0u8; 8];
            if reader.read_exact(&mut ext).is_err() {
                break;
            }
            (u64::from_be_bytes(ext), 16u64)
        } else {
            (u64::from(size32), 8u64)
        };

        if box_size < header_len || pos.saturating_add(box_size) > file_len {
            break;
        }
        if box_type == b"mdat" {
            let payload_start = pos + header_len;
            let payload_end = pos + box_size;
            let payload_len = payload_end.saturating_sub(payload_start);
            let is_larger = best_mdat.is_none_or(|(s, e)| payload_len > e.saturating_sub(s));
            if payload_len > 0 && is_larger {
                best_mdat = Some((payload_start, payload_end));
            }
        }
        pos = pos.saturating_add(box_size);
    }

    Ok(best_mdat)
}

/// 剥离文件尾部的 ID3v1（128 字节）与 APEv2 标签块。
fn strip_trailing_tags<R: Read + Seek>(
    reader: &mut R,
    data_start: u64,
    file_len: u64,
) -> MeloResult<u64> {
    let mut end = file_len;

    // 1. 剥离尾部 ID3v1（末尾 128 字节以 "TAG" 开头）
    if end >= data_start + 128 {
        reader
            .seek(SeekFrom::Start(end - 128))
            .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
        let mut sig = [0u8; 3];
        if reader.read_exact(&mut sig).is_ok() && &sig == b"TAG" {
            end -= 128;
        }
    }

    // 2. 剥离尾部 APEv2（末尾 32 字节 footer 以 "APETAGEX" 开头）
    if end >= data_start + 32 {
        reader
            .seek(SeekFrom::Start(end - 32))
            .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
        let mut footer = [0u8; 32];
        if reader.read_exact(&mut footer).is_ok() && &footer[0..8] == b"APETAGEX" {
            let tag_size = u32::from_le_bytes([footer[12], footer[13], footer[14], footer[15]]);
            let flags = u32::from_le_bytes([footer[20], footer[21], footer[22], footer[23]]);
            let has_header = (flags & (1 << 31)) != 0;
            let total = u64::from(tag_size).saturating_add(if has_header { 32 } else { 0 });
            if total > 0 && end >= data_start + total {
                end -= total;
            }
        }
    }

    Ok(end)
}

/// 对音频有效区间 `[start, end)` 进行长度 + 头/中/尾各 64 KiB 抽样 SHA-256 哈希。
fn hash_audio_range<R: Read + Seek>(reader: &mut R, start: u64, end: u64) -> MeloResult<String> {
    let len = end.saturating_sub(start);
    let mut hasher = Sha256::new();
    hasher.update(len.to_le_bytes());

    if len <= SAMPLE_WINDOW_BYTES * 3 {
        feed_range(reader, start, len, &mut hasher)?;
    } else {
        let mid = start + (len - SAMPLE_WINDOW_BYTES) / 2;
        let tail = end - SAMPLE_WINDOW_BYTES;
        feed_range(reader, start, SAMPLE_WINDOW_BYTES, &mut hasher)?;
        feed_range(reader, mid, SAMPLE_WINDOW_BYTES, &mut hasher)?;
        feed_range(reader, tail, SAMPLE_WINDOW_BYTES, &mut hasher)?;
    }

    let digest = hasher.finalize();
    Ok(format!("sample-sha256:{}", encode_lower_hex(&digest[..16])))
}

fn feed_range<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    len: u64,
    hasher: &mut Sha256,
) -> MeloResult<()> {
    reader
        .seek(SeekFrom::Start(start))
        .map_err(|err| MeloError::Message(format!("audio_hash_seek_failed:{err}")))?;
    let mut remaining = len;
    let mut buf = [0u8; 16 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = reader
            .read(&mut buf[..to_read])
            .map_err(|err| MeloError::Message(format!("audio_hash_read_failed:{err}")))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    Ok(())
}

fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}
