//! 声学指纹相似度比对、音质评分、倒排索引加速查重与重复分组构建。

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusty_chromaprint::{Configuration, match_fingerprints};

use super::types::{
    DuplicateCandidateRow, DuplicateGroup, DuplicateMatchKind, DuplicateTrackItem, DuplicatesReport,
};

/// 有效声学指纹比对所需的最小子指纹数量（约 2.5 秒以上有效音频）。
const MIN_SUBFINGERPRINTS: usize = 20;

/// 22-bit 倒排桶掩码（4,194,304 桶，3,500 首曲库平均每桶仅 ~0.2 首，几乎消除随机撞桶）。
const INVERTED_KEY_MASK: u32 = 0x003F_FFFF;

/// 每首歌参与倒排桶建索引的最大连续子指纹数（约 33 秒连续窗口，兼顾召回率与百毫秒级速度）。
const MAX_INDEXED_SUBFINGERPRINTS: usize = 260;

/// 倒排桶高频过滤阈值（同一 22-bit 特征桶超过该曲目数时视为静音或公共片头噪声，跳过防退化）。
const MAX_BUCKET_POSTINGS: usize = 24;

/// 滑动窗口默认最大偏移（子指纹个数，约 ±5 秒，兼容 MP3 编码延迟与不同版本片头静音）。
const MAX_SLIDE_OFFSET: isize = 40;

/// 在指定对齐偏移下计算两条子指纹的位级相似度，支持 8 路展开累加与提前中止（Early Abort）。
#[inline]
fn similarity_at_offset(
    fp1: &[u32],
    fp2: &[u32],
    offset: isize,
    min_overlap: usize,
    min_similarity: f64,
) -> Option<f64> {
    let (start1, start2) = if offset >= 0 {
        (0usize, offset as usize)
    } else {
        ((-offset) as usize, 0usize)
    };
    if start1 >= fp1.len() || start2 >= fp2.len() {
        return None;
    }
    let overlap = (fp1.len() - start1).min(fp2.len() - start2);
    if overlap < min_overlap {
        return None;
    }

    let total_bits = (overlap as u64) * 32;
    let max_diff_bits = if min_similarity > 0.0 {
        ((1.0 - min_similarity) * total_bits as f64).floor() as u64
    } else {
        total_bits
    };

    let s1 = &fp1[start1..start1 + overlap];
    let s2 = &fp2[start2..start2 + overlap];
    let mut diff_bits: u64 = 0;
    let mut i = 0usize;
    while i + 8 <= overlap {
        diff_bits += u64::from((s1[i] ^ s2[i]).count_ones())
            + u64::from((s1[i + 1] ^ s2[i + 1]).count_ones())
            + u64::from((s1[i + 2] ^ s2[i + 2]).count_ones())
            + u64::from((s1[i + 3] ^ s2[i + 3]).count_ones())
            + u64::from((s1[i + 4] ^ s2[i + 4]).count_ones())
            + u64::from((s1[i + 5] ^ s2[i + 5]).count_ones())
            + u64::from((s1[i + 6] ^ s2[i + 6]).count_ones())
            + u64::from((s1[i + 7] ^ s2[i + 7]).count_ones());
        if diff_bits > max_diff_bits {
            return None;
        }
        i += 8;
    }
    while i < overlap {
        diff_bits += u64::from((s1[i] ^ s2[i]).count_ones());
        i += 1;
    }
    if diff_bits > max_diff_bits {
        return None;
    }
    let sim = 1.0 - (diff_bits as f64 / total_bits as f64);
    Some((sim * 10_000.0).round() / 10_000.0)
}

/// 利用倒排桶投票得出的候选对齐偏移执行极速汉明距离精算（带提前中止）。
fn compute_fingerprint_similarity_with_hint(
    fp1: &[u32],
    fp2: &[u32],
    hint_offset: Option<isize>,
    min_similarity: f64,
) -> f64 {
    let min_len = fp1.len().min(fp2.len());
    if min_len < MIN_SUBFINGERPRINTS {
        return 0.0;
    }

    let min_overlap = ((min_len as f64) * 0.6)
        .ceil()
        .max(MIN_SUBFINGERPRINTS as f64) as usize;
    let min_overlap = min_overlap.min(min_len);
    let mut best = 0.0f64;

    if let Some(hint) = hint_offset {
        for jitter in -3isize..=3 {
            let floor = best.max(min_similarity);
            if let Some(sim) = similarity_at_offset(fp1, fp2, hint + jitter, min_overlap, floor)
                && sim > best
            {
                best = sim;
            }
        }
        if best >= min_similarity || min_len >= 80 {
            return best;
        }
    }

    for offset in -MAX_SLIDE_OFFSET..=MAX_SLIDE_OFFSET {
        let floor = best.max(min_similarity);
        if let Some(sim) = similarity_at_offset(fp1, fp2, offset, min_overlap, floor)
            && sim > best
        {
            best = sim;
        }
    }
    best
}

/// 计算两条 Chromaprint 原始子指纹在允许片头静音偏移下的最高位级相似度（`0.0..=1.0`）。
///
/// 算法：
/// 1. 优先在小范围滑动偏移（`±40` 子指纹 ≈ `±5s`）上以 8 路展开 + 提前中止精算；
/// 2. 若未达高相似且指纹长度支持，再补充 `rusty_chromaprint::match_fingerprints` 长偏移候选对齐；
/// 3. 返回最佳对齐下的位匹配率 `1.0 - hamming_bits / (overlap * 32)`。
///
/// # 参数
/// - `fp1`：第一条歌曲的原始子指纹数组
/// - `fp2`：第二条歌曲的原始子指纹数组
///
/// # 返回值
/// - `f64`：相似度（`0.0..=1.0`）
pub fn compute_fingerprint_similarity(fp1: &[u32], fp2: &[u32]) -> f64 {
    let min_len = fp1.len().min(fp2.len());
    if min_len < MIN_SUBFINGERPRINTS {
        return 0.0;
    }

    let min_overlap = ((min_len as f64) * 0.6).ceil() as usize;
    let min_overlap = min_overlap.max(MIN_SUBFINGERPRINTS).min(min_len);

    let mut best = 0.0f64;
    for offset in -MAX_SLIDE_OFFSET..=MAX_SLIDE_OFFSET {
        if let Some(sim) = similarity_at_offset(fp1, fp2, offset, min_overlap, best)
            && sim > best
        {
            best = sim;
        }
    }

    if best < 0.85 {
        let config = Configuration::preset_test2();
        if let Ok(segments) = match_fingerprints(fp1, fp2, &config) {
            for seg in segments.iter().take(6) {
                let base_offset = seg.offset2 as isize - seg.offset1 as isize;
                for jitter in -2..=2 {
                    let offset = base_offset + jitter;
                    if (-MAX_SLIDE_OFFSET..=MAX_SLIDE_OFFSET).contains(&offset) {
                        continue;
                    }
                    if let Some(sim) = similarity_at_offset(fp1, fp2, offset, min_overlap, best)
                        && sim > best
                    {
                        best = sim;
                    }
                }
            }
        }
    }

    best
}

/// 判断音频格式是否为无损格式。
fn is_lossless_format(format: Option<&str>) -> bool {
    matches!(
        format.map(|f| f.to_ascii_lowercase()).as_deref(),
        Some("flac" | "alac" | "wav" | "aiff" | "aif" | "ape" | "wv" | "dsf" | "dff")
    )
}

/// 判断音频文件名是否带有常见的整理冲突重命名后缀（如 beets / 同步盘生成的 `.1`、`.2`、`(1)`、` - Copy`、` - 副本`）。
///
/// 约束：避免误伤正常曲名中的版本号或编号（如 `2.0`、`Ver.1`、`Op.1`、`Pt.2`、`No.1`、`Vol.1`）。
///
/// # 参数
/// - `path`：音频文件路径或相对路径
///
/// # 返回值
/// - `bool`：命中冲突副本命名模式时返回 `true`
pub(crate) fn is_conflict_copy_filename(path: &str) -> bool {
    let Some(stem) = Path::new(path).file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        return false;
    }

    // 1. 整理脚本 / beets 冲突后缀：`<name>.1` / `<name>.2`（1..=3 位纯数字）
    if let Some((prefix, suffix)) = trimmed.rsplit_once('.')
        && !prefix.is_empty()
        && !suffix.is_empty()
        && suffix.len() <= 3
        && suffix.bytes().all(|b| b.is_ascii_digit())
    {
        // 排除 `2.0`、`1.5` 等小数/版本号，以及 `Ver.1` / `Op.1` / `Pt.2` / `No.1` 等正常缩写
        let prev_char = prefix.chars().last();
        if !prev_char.is_some_and(|c| c.is_ascii_digit()) {
            let last_token = prefix
                .rsplit(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_benign_abbrev = matches!(
                last_token.as_str(),
                "v" | "ver"
                    | "version"
                    | "pt"
                    | "part"
                    | "vol"
                    | "no"
                    | "op"
                    | "ep"
                    | "ch"
                    | "cd"
                    | "disc"
                    | "disk"
                    | "rev"
            );
            if !is_benign_abbrev {
                return true;
            }
        }
    }

    // 2. 系统 / 下载器括号编号后缀：`<name> (1)`、`<name>(2)`、`<name>（1）`
    let paren_inner = trimmed
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once('(').map(|(_, inner)| inner))
        .or_else(|| {
            trimmed
                .strip_suffix('）')
                .and_then(|s| s.rsplit_once('（').map(|(_, inner)| inner))
        });
    if let Some(inner) = paren_inner
        && !inner.is_empty()
        && inner.len() <= 3
        && inner.bytes().all(|b| b.is_ascii_digit())
    {
        return true;
    }

    // 3. 明确复制/副本后缀：` - Copy`、` - 副本`、`_copy`
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(" - copy")
        || lower.ends_with("_copy")
        || lower.ends_with(" copy")
        || trimmed.ends_with(" - 副本")
        || trimmed.ends_with(" 副本")
        || trimmed.ends_with("_副本")
    {
        return true;
    }

    false
}

/// 计算单首曲目的综合音质与元数据完整度评分，并生成人类可读推荐理由。
///
/// 排序原则：无损格式 > 采样率/位深/码率 > 规范非冲突文件名（`.1`/`(1)`/`副本` 降权）> 内嵌封面与歌词完整度 > 个人收藏与星级 > 播放次数。
///
/// # 参数
/// - `row`：待评分曲目候选行
///
/// # 返回值
/// - `(i64, String)`：`(综合评分, 推荐理由描述)`
pub(crate) fn score_track_quality(row: &DuplicateCandidateRow) -> (i64, String) {
    let mut score: i64 = 0;
    let mut reasons = Vec::new();
    let fmt_upper = row
        .format
        .as_deref()
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "AUDIO".to_string());

    let lossless = is_lossless_format(row.format.as_deref());
    if lossless {
        score += 1000;
        reasons.push(format!("{fmt_upper} 无损"));
    } else if matches!(
        row.format
            .as_deref()
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("m4a" | "aac" | "opus" | "ogg")
    ) {
        score += 300;
        reasons.push(fmt_upper.clone());
    } else {
        score += 200;
        reasons.push(fmt_upper.clone());
    }

    if let Some(br) = row.bitrate.filter(|&b| b > 0) {
        if lossless {
            score += br.min(2500) / 10;
        } else {
            score += br.min(512);
        }
        reasons.push(format!("{br} kbps"));
    }

    if let Some(sr) = row.sample_rate.filter(|&s| s > 0) {
        score += (sr / 1000).min(384) * 2;
        let khz = (sr as f64) / 1000.0;
        if let Some(bd) = row.bit_depth.filter(|&b| b > 0) {
            score += bd.min(32) * 5;
            reasons.push(format!("{khz:.1}kHz/{bd}bit"));
        } else {
            reasons.push(format!("{khz:.1}kHz"));
        }
    } else if let Some(bd) = row.bit_depth.filter(|&b| b > 0) {
        score += bd.min(32) * 5;
        reasons.push(format!("{bd}bit"));
    }

    // 文件体积作为微弱加权（同规格下更大往往保留了完整头/封面或更少截断）
    score += (row.file_size / (2 * 1024 * 1024)).min(30);

    match (row.has_embedded_artwork, row.has_lyrics) {
        (true, true) => {
            score += 70;
            reasons.push("含封面与歌词".to_string());
        }
        (true, false) => {
            score += 40;
            reasons.push("含封面".to_string());
        }
        (false, true) => {
            score += 30;
            reasons.push("含歌词".to_string());
        }
        (false, false) => {}
    }

    if row.is_favorite {
        score += 80;
        reasons.push("已收藏".to_string());
    }
    if row.rating > 0 {
        score += row.rating * 15;
    }
    score += row.play_count.min(50);

    // 冲突重命名副本（如 `.1`、`(1)`、` - Copy`、` - 副本`）显著降权，
    // 保证同规格重复时优先推荐保留规范命名的主文件，而不影响无损压倒有损的音质优先级
    let path_for_check = row.relative_path.as_deref().unwrap_or(row.path.as_str());
    if is_conflict_copy_filename(path_for_check) {
        score -= 200;
        reasons.push("疑似冲突副本命名".to_string());
    }

    (score, reasons.join(" · "))
}

/// 判断两首曲目时长是否在允许查重窗口内（防止短版 TV Size 与完整版误判）。
fn durations_compatible(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(da), Some(db)) if da > 0.0 && db > 0.0 => {
            let min_d = da.min(db);
            let tolerance = (min_d * 0.12).max(12.0);
            (da - db).abs() <= tolerance
        }
        _ => true,
    }
}

/// 简单并查集（Union-Find），用于将两两命中的重复边聚合成重复曲目分组。
struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.parent[rb] = ra;
            } else {
                self.parent[ra] = rb;
            }
        }
    }
}

/// 计算 3 组互补 22-bit LSH 倒排桶键：
/// - Band 0：保留 `[0..22)`（容忍高 10 bit 翻转）；
/// - Band 1：保留循环右移 11 位后的低 22 bit（容忍 `[1..11)` 翻转）；
/// - Band 2：拼接 `[0..11)` 与 `[16..27)`（容忍相隔 16 bit 的双窗口 `[11..16)` + `[27..32)` 同步翻转）。
#[inline]
fn extract_band_key22(subfp: u32, band: usize) -> u32 {
    match band {
        0 => subfp & INVERTED_KEY_MASK,
        1 => subfp.rotate_right(11) & INVERTED_KEY_MASK,
        _ => (subfp & 0x07FF) | (((subfp >> 16) & 0x07FF) << 11),
    }
}

/// 22-bit × 3 互补频带全连续 `Vec<u64>` 排序倒排索引 + 桶内时长预筛 + 偏移众数投票 + 提前中止精算。
///
/// 全程零 `HashMap` 碎片分配：
/// - 桶空间 4,194,304（较旧 14-bit 扩大 256×），3,500 首曲库平均每桶仅 ~0.2 首；
/// - 桶内直接过滤时长不兼容曲目对，候选碰撞压缩至极小 `Vec<u64>` 并原地排序聚类；
/// - 从碰撞对直接得出主导偏移差 `pos_b - pos_a`，精算阶段仅检查 7 个邻近偏移并带 8 路提前中止。
pub(super) fn compute_acoustic_edges_fast(
    candidates: &[DuplicateCandidateRow],
    existing_edges: &HashMap<(usize, usize), (DuplicateMatchKind, f64)>,
    min_similarity: f64,
) -> Vec<(usize, usize, f64)> {
    let mut fp_indices = Vec::new();
    let mut total_samples = 0usize;
    for (idx, row) in candidates.iter().enumerate() {
        let Some(fp) = row.raw_subfingerprints.as_deref() else {
            continue;
        };
        if fp.len() < MIN_SUBFINGERPRINTS {
            continue;
        }
        fp_indices.push(idx);
        let start = if fp.len() > 60 { 10 } else { 0 };
        let count = fp
            .len()
            .saturating_sub(start)
            .min(MAX_INDEXED_SUBFINGERPRINTS);
        total_samples += count;
    }

    if fp_indices.len() < 2 {
        return Vec::new();
    }

    // postings u64: [key22 (22 bits) << 40] | [song_idx (24 bits) << 16] | [pos (16 bits)]
    // pair_hits u64: [a_idx (24 bits) << 40] | [b_idx (24 bits) << 16] | [delta_biased (16 bits)]
    let mut postings = Vec::<u64>::with_capacity(total_samples);
    let mut pair_hits = Vec::<u64>::with_capacity(total_samples / 4);
    let mut run_songs = Vec::<(usize, u16)>::with_capacity(MAX_BUCKET_POSTINGS + 2);

    for band in 0..3usize {
        postings.clear();
        for &idx in &fp_indices {
            let Some(fp) = candidates[idx].raw_subfingerprints.as_deref() else {
                continue;
            };
            let start = if fp.len() > 60 { 10 } else { 0 };
            let end = (start + MAX_INDEXED_SUBFINGERPRINTS).min(fp.len());
            let idx_bits = (idx as u64) << 16;
            for (pos, &subfp) in fp.iter().enumerate().take(end).skip(start) {
                let key = u64::from(extract_band_key22(subfp, band));
                postings.push((key << 40) | idx_bits | (pos as u64));
            }
        }

        postings.sort_unstable();

        let mut i = 0usize;
        while i < postings.len() {
            let key = postings[i] >> 40;
            let mut j = i + 1;
            while j < postings.len() && (postings[j] >> 40) == key {
                j += 1;
            }

            if j - i >= 2 {
                run_songs.clear();
                let mut prev_song = usize::MAX;
                let mut overflow = false;
                for &packed in &postings[i..j] {
                    let song_idx = ((packed >> 16) & 0x00FF_FFFF) as usize;
                    if song_idx == prev_song {
                        continue;
                    }
                    prev_song = song_idx;
                    if run_songs.len() >= MAX_BUCKET_POSTINGS {
                        overflow = true;
                        break;
                    }
                    let pos = (packed & 0xFFFF) as u16;
                    run_songs.push((song_idx, pos));
                }

                if !overflow && run_songs.len() >= 2 {
                    for a_i in 0..run_songs.len() {
                        let (a, pos_a) = run_songs[a_i];
                        let dur_a = candidates[a].duration_seconds;
                        let a_bits = (a as u64) << 40;
                        for &(b, pos_b) in &run_songs[(a_i + 1)..] {
                            // run_songs 因按 song_idx 排序已保证 a < b
                            if !durations_compatible(dur_a, candidates[b].duration_seconds) {
                                continue;
                            }
                            if !existing_edges.is_empty() && existing_edges.contains_key(&(a, b)) {
                                continue;
                            }
                            let delta = pos_b as i32 - pos_a as i32;
                            if delta.abs() > 30_000 {
                                continue;
                            }
                            let delta_biased = (delta + 32_768) as u64;
                            pair_hits.push(a_bits | ((b as u64) << 16) | delta_biased);
                        }
                    }
                }
            }

            i = j;
        }
    }

    pair_hits.sort_unstable();

    let mut out = Vec::new();
    let mut verified_pairs = HashSet::new();

    let mut p = 0usize;
    while p < pair_hits.len() {
        let pair_key = pair_hits[p] >> 16;
        let mut q = p + 1;
        while q < pair_hits.len() && (pair_hits[q] >> 16) == pair_key {
            q += 1;
        }
        let hits = q - p;

        let idx_a = (pair_key >> 24) as usize;
        let idx_b = (pair_key & 0x00FF_FFFF) as usize;
        if let (Some(fp_a), Some(fp_b)) = (
            candidates[idx_a].raw_subfingerprints.as_deref(),
            candidates[idx_b].raw_subfingerprints.as_deref(),
        ) {
            let min_hits = if fp_a.len().min(fp_b.len()) < 80 {
                2
            } else {
                3
            };
            if hits >= min_hits {
                // 从已排序的 delta_biased 切片中找众数偏移（±1 容差），无需额外分配
                let mut best_delta = 0isize;
                let mut best_votes = 0usize;
                let mut cur = p;
                while cur < q {
                    let d0 = (pair_hits[cur] & 0xFFFF) as i32;
                    let mut end = cur + 1;
                    while end < q && ((pair_hits[end] & 0xFFFF) as i32) - d0 <= 1 {
                        end += 1;
                    }
                    let votes = end - cur;
                    if votes > best_votes {
                        best_votes = votes;
                        best_delta = (d0 - 32_768) as isize;
                    }
                    cur += 1;
                }

                // 要求至少有 2 次一致偏移命中（过滤随机不同位置的偶发碰撞）
                if best_votes >= 2 || fp_a.len().min(fp_b.len()) < 80 {
                    let sim = compute_fingerprint_similarity_with_hint(
                        fp_a,
                        fp_b,
                        Some(best_delta),
                        min_similarity,
                    );
                    if sim >= min_similarity {
                        out.push((idx_a, idx_b, sim));
                        verified_pairs.insert((idx_a, idx_b));
                    }
                }
            }
        }

        p = q;
    }

    // 极小曲库（<= 40 首）补充全对兜底，保障极端短/失真样本测试 100% 召回
    if fp_indices.len() <= 40 {
        for i in 0..fp_indices.len() {
            for j in (i + 1)..fp_indices.len() {
                let a = fp_indices[i];
                let b = fp_indices[j];
                if existing_edges.contains_key(&(a, b)) || verified_pairs.contains(&(a, b)) {
                    continue;
                }
                let row_a = &candidates[a];
                let row_b = &candidates[b];
                if !durations_compatible(row_a.duration_seconds, row_b.duration_seconds) {
                    continue;
                }
                if let (Some(fp_a), Some(fp_b)) = (
                    row_a.raw_subfingerprints.as_deref(),
                    row_b.raw_subfingerprints.as_deref(),
                ) {
                    let sim =
                        compute_fingerprint_similarity_with_hint(fp_a, fp_b, None, min_similarity);
                    if sim >= min_similarity {
                        out.push((a, b, sim));
                    }
                }
            }
        }
    }

    out
}

/// 基于已预计算（或缓存命中）的声学相似边与曲目元数据组装分组查重报告，跳过重复倒排桶计算。
pub(super) fn assemble_duplicates_report_from_edges(
    candidates: &[DuplicateCandidateRow],
    dismissed_pairs: &HashSet<(i64, i64)>,
    cached_acoustic_edges: &[(i64, i64, f64)],
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> DuplicatesReport {
    let clamped_threshold = min_similarity.clamp(0.70, 0.99);
    let n = candidates.len();
    if n < 2 {
        return DuplicatesReport {
            total_groups: 0,
            total_duplicate_tracks: 0,
            exact_hash_groups: 0,
            acoustid_groups: 0,
            acoustic_groups: 0,
            dismissed_pairs_count: dismissed_pairs.len(),
            min_similarity: clamped_threshold,
            groups: Vec::new(),
        };
    }

    let mut matched_edges: HashMap<(usize, usize), (DuplicateMatchKind, f64)> = HashMap::new();
    let mut id_to_idx: HashMap<i64, usize> = HashMap::with_capacity(n);
    for (idx, row) in candidates.iter().enumerate() {
        id_to_idx.insert(row.song_id, idx);
    }

    // 1. ExactHash
    let mut hash_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(hash) = row.audio_hash.as_deref().filter(|h| !h.is_empty()) {
            hash_buckets.entry(hash).or_default().push(idx);
        }
    }
    for indices in hash_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges.insert(pair, (DuplicateMatchKind::ExactHash, 1.0));
        }
    }

    // 2. AcoustID
    let mut acoustid_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(aid) = row.acoustid_id.as_deref().filter(|s| !s.is_empty()) {
            acoustid_buckets.entry(aid).or_default().push(idx);
        }
    }
    for indices in acoustid_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges
                .entry(pair)
                .or_insert((DuplicateMatchKind::Acoustid, 1.0));
        }
    }

    // 3. 复用缓存的声学相似边（按当前阈值过滤）
    for &(song_a, song_b, sim) in cached_acoustic_edges {
        if sim < clamped_threshold {
            continue;
        }
        if let (Some(&ia), Some(&ib)) = (id_to_idx.get(&song_a), id_to_idx.get(&song_b))
            && ia != ib
        {
            let pair = if ia < ib { (ia, ib) } else { (ib, ia) };
            matched_edges
                .entry(pair)
                .or_insert((DuplicateMatchKind::Acoustic, sim));
        }
    }

    build_groups_from_matched_edges(
        candidates,
        &matched_edges,
        dismissed_pairs,
        clamped_threshold,
        include_dismissed,
        match_kind_filter,
    )
}

/// 规范化一对曲目 ID 为 `(min_id, max_id)`。
pub fn canonical_pair(a: i64, b: i64) -> (i64, i64) {
    if a <= b { (a, b) } else { (b, a) }
}

/// 对候选曲目集执行「精确音频哈希 + 同 AcoustID + 倒排桶召回与滑动窗口声学指纹精算」三合一查重。
///
/// # 参数
/// - `candidates`：曲库候选曲目列表（附音质字段与原始子指纹）
/// - `dismissed_pairs`：用户已标记「忽略 / 非重复」的 `(song_id_a, song_id_b)` 集合
/// - `min_similarity`：声学指纹相似度阈值（`0.70..=0.99`，默认 `0.85`）
/// - `include_dismissed`：是否包含已忽略的重复组
/// - `match_kind_filter`：可选按命中类型过滤
///
/// # 返回值
/// - `DuplicatesReport`：完整分组查重报告
#[cfg(test)]
pub(crate) fn detect_duplicates_in_memory(
    candidates: &[DuplicateCandidateRow],
    dismissed_pairs: &HashSet<(i64, i64)>,
    min_similarity: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> DuplicatesReport {
    let clamped_threshold = min_similarity.clamp(0.70, 0.99);
    let n = candidates.len();
    if n < 2 {
        return DuplicatesReport {
            total_groups: 0,
            total_duplicate_tracks: 0,
            exact_hash_groups: 0,
            acoustid_groups: 0,
            acoustic_groups: 0,
            dismissed_pairs_count: dismissed_pairs.len(),
            min_similarity: clamped_threshold,
            groups: Vec::new(),
        };
    }

    // 记录已命中的边：(idx_a, idx_b) -> (DuplicateMatchKind, similarity)
    let mut matched_edges: HashMap<(usize, usize), (DuplicateMatchKind, f64)> = HashMap::new();

    // 1. 精确音频体哈希分组（ExactHash）
    let mut hash_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(hash) = row.audio_hash.as_deref().filter(|h| !h.is_empty()) {
            hash_buckets.entry(hash).or_default().push(idx);
        }
    }
    for indices in hash_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges.insert(pair, (DuplicateMatchKind::ExactHash, 1.0));
        }
    }

    // 2. 同 AcoustID 标签分组（Acoustid）
    let mut acoustid_buckets: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, row) in candidates.iter().enumerate() {
        if let Some(aid) = row.acoustid_id.as_deref().filter(|s| !s.is_empty()) {
            acoustid_buckets.entry(aid).or_default().push(idx);
        }
    }
    for indices in acoustid_buckets.values() {
        if indices.len() < 2 {
            continue;
        }
        let anchor = indices[0];
        for &other in &indices[1..] {
            let pair = if anchor < other {
                (anchor, other)
            } else {
                (other, anchor)
            };
            matched_edges
                .entry(pair)
                .or_insert((DuplicateMatchKind::Acoustid, 1.0));
        }
    }

    // 3. 声学指纹 20-bit × 2 频带紧凑 u64 排序倒排索引 + 偏移投票 + 提前中止精算（Acoustic）
    let acoustic_edges = compute_acoustic_edges_fast(candidates, &matched_edges, clamped_threshold);
    for (idx_a, idx_b, sim) in acoustic_edges {
        matched_edges
            .entry((idx_a, idx_b))
            .or_insert((DuplicateMatchKind::Acoustic, sim));
    }

    build_groups_from_matched_edges(
        candidates,
        &matched_edges,
        dismissed_pairs,
        clamped_threshold,
        include_dismissed,
        match_kind_filter,
    )
}

/// 将已命中的重复边通过并查集聚合成排好序的 `DuplicatesReport`。
fn build_groups_from_matched_edges(
    candidates: &[DuplicateCandidateRow],
    matched_edges: &HashMap<(usize, usize), (DuplicateMatchKind, f64)>,
    dismissed_pairs: &HashSet<(i64, i64)>,
    clamped_threshold: f64,
    include_dismissed: bool,
    match_kind_filter: Option<DuplicateMatchKind>,
) -> DuplicatesReport {
    let n = candidates.len();
    // 4. 并查集聚合重复分组
    let mut dsu = DisjointSet::new(n);
    for &(a, b) in matched_edges.keys() {
        dsu.union(a, b);
    }

    let mut comp_members: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut involved = HashSet::new();
    for &(a, b) in matched_edges.keys() {
        involved.insert(a);
        involved.insert(b);
    }
    for idx in involved {
        let root = dsu.find(idx);
        comp_members.entry(root).or_default().push(idx);
    }

    let mut groups = Vec::new();
    let mut exact_hash_groups = 0usize;
    let mut acoustid_groups = 0usize;
    let mut acoustic_groups = 0usize;

    for mut members in comp_members.into_values() {
        if members.len() < 2 {
            continue;
        }
        members.sort_unstable();

        // 判断该组是否全部配对均已被用户标记忽略
        let mut all_dismissed = true;
        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                let pair = canonical_pair(
                    candidates[members[i]].song_id,
                    candidates[members[j]].song_id,
                );
                if !dismissed_pairs.contains(&pair) {
                    all_dismissed = false;
                    break;
                }
            }
            if !all_dismissed {
                break;
            }
        }
        if all_dismissed && !include_dismissed {
            continue;
        }

        // 决定组内主匹配类型与代表相似度
        let mut has_exact = false;
        let mut has_acoustid = false;
        let mut has_acoustic = false;
        let mut max_sim = 0.0f64;

        for i in 0..members.len() {
            for j in (i + 1)..members.len() {
                let pair = (members[i], members[j]);
                if let Some(&(kind, sim)) = matched_edges.get(&pair) {
                    match kind {
                        DuplicateMatchKind::ExactHash => has_exact = true,
                        DuplicateMatchKind::Acoustid => has_acoustid = true,
                        DuplicateMatchKind::Acoustic => has_acoustic = true,
                    }
                    if sim > max_sim {
                        max_sim = sim;
                    }
                }
            }
        }

        // 如果组内既有完全相同又有跨格式，优先以跨格式/最高辨识信号展示：
        // 若所有边都是 exact_hash => ExactHash；若存在 acoustic => Acoustic（更突出跨格式发现）；否则 Acoustid
        let match_kind = if has_acoustic {
            DuplicateMatchKind::Acoustic
        } else if has_exact {
            DuplicateMatchKind::ExactHash
        } else if has_acoustid {
            DuplicateMatchKind::Acoustid
        } else {
            DuplicateMatchKind::Acoustic
        };

        if let Some(filter) = match_kind_filter
            && filter != match_kind
        {
            continue;
        }

        match match_kind {
            DuplicateMatchKind::ExactHash => exact_hash_groups += 1,
            DuplicateMatchKind::Acoustid => acoustid_groups += 1,
            DuplicateMatchKind::Acoustic => acoustic_groups += 1,
        }

        let mut song_ids: Vec<i64> = members.iter().map(|&idx| candidates[idx].song_id).collect();
        song_ids.sort_unstable();
        let group_id = song_ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join("-");

        let mut tracks: Vec<DuplicateTrackItem> = members
            .iter()
            .map(|&idx| {
                let row = &candidates[idx];
                let (quality_score, keep_reason) = score_track_quality(row);
                DuplicateTrackItem {
                    song_id: row.song_id,
                    title: row.title.clone(),
                    artist: row.artist.clone(),
                    album: row.album.clone(),
                    path: row.path.clone(),
                    relative_path: row.relative_path.clone(),
                    root_id: row.root_id,
                    root_name: row.root_name.clone(),
                    read_only: row.read_only,
                    format: row.format.clone(),
                    bitrate: row.bitrate,
                    sample_rate: row.sample_rate,
                    bit_depth: row.bit_depth,
                    channels: row.channels,
                    duration_seconds: row.duration_seconds,
                    file_size: row.file_size,
                    has_embedded_artwork: row.has_embedded_artwork,
                    has_lyrics: row.has_lyrics,
                    is_favorite: row.is_favorite,
                    rating: row.rating,
                    play_count: row.play_count,
                    quality_score,
                    recommended_keep: false,
                    keep_reason,
                    acoustid_id: row.acoustid_id.clone(),
                    fingerprint_source: row.fingerprint_source.clone(),
                }
            })
            .collect();

        // 按综合评分降序 -> 非冲突副本优先 -> 文件体积降序 -> 路径更短规范优先 -> song_id 升序排列，首位为「推荐保留」
        tracks.sort_by(|a, b| {
            let a_copy = is_conflict_copy_filename(a.relative_path.as_deref().unwrap_or(&a.path));
            let b_copy = is_conflict_copy_filename(b.relative_path.as_deref().unwrap_or(&b.path));
            b.quality_score
                .cmp(&a.quality_score)
                .then_with(|| a_copy.cmp(&b_copy))
                .then_with(|| b.file_size.cmp(&a.file_size))
                .then_with(|| a.path.len().cmp(&b.path.len()))
                .then_with(|| a.song_id.cmp(&b.song_id))
        });
        let recommended_keep_song_id = tracks[0].song_id;
        tracks[0].recommended_keep = true;

        groups.push(DuplicateGroup {
            group_id,
            match_kind,
            similarity: if max_sim > 0.0 { max_sim } else { 1.0 },
            dismissed: all_dismissed,
            recommended_keep_song_id,
            tracks,
        });
    }

    // 重复组按「未忽略优先 -> 组内曲目数降序 -> 相似度降序 -> 标题升序」排序
    groups.sort_by(|a, b| {
        a.dismissed
            .cmp(&b.dismissed)
            .then_with(|| b.tracks.len().cmp(&a.tracks.len()))
            .then_with(|| {
                b.similarity
                    .partial_cmp(&a.similarity)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| {
                let ta = a.tracks.first().map(|t| t.title.as_str()).unwrap_or("");
                let tb = b.tracks.first().map(|t| t.title.as_str()).unwrap_or("");
                ta.cmp(tb)
            })
    });

    let total_duplicate_tracks = groups.iter().map(|g| g.tracks.len()).sum();

    DuplicatesReport {
        total_groups: groups.len(),
        total_duplicate_tracks,
        exact_hash_groups,
        acoustid_groups,
        acoustic_groups,
        dismissed_pairs_count: dismissed_pairs.len(),
        min_similarity: clamped_threshold,
        groups,
    }
}
