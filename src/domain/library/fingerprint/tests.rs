use std::collections::HashSet;
use std::path::Path;

use super::{
    DuplicateCandidateRow, DuplicateMatchKind, compress_chromaprint_base64,
    compute_chromaprint_from_path, compute_fingerprint_similarity, decode_raw_fingerprint,
    decompress_chromaprint_base64, detect_duplicates_in_memory, encode_raw_fingerprint,
    is_conflict_copy_filename, score_track_quality,
};

#[test]
fn chromaprint_compress_and_decompress_roundtrips_exactly() {
    let sample: Vec<u32> = vec![
        0x0FCAF446, 0xE3519E89, 0xD3494DD6, 0x8F219806, 0x9200D530, 0x06B1D52F, 0xB48CC681,
        0x428991C3, 0x59AFBD6B, 0x6ECFB2E5, 0xE8EB7BC3, 0x99A44270, 0x31FFEC13, 0x4A4D81DA,
        0x53887C82, 0x2BB7BEC2, 0xAB895A65, 0x9D7C0AE4, 0xDA356857, 0xE030F7D8, 0x4D428EEE,
        0x0558E019, 0xC3278998, 0xA1D035E4, 0x582E98E5, 0x44C8B708, 0x2E8BA9E2, 0xCB13BC48,
        0xB169A3D8, 0x861274AF, 0x1213EF1C, 0x1F9F06B8,
    ];

    let encoded = compress_chromaprint_base64(&sample);
    assert!(!encoded.is_empty());

    let (alg_ver, decoded) = decompress_chromaprint_base64(&encoded).expect("应能无损解压");
    assert_eq!(alg_ver, 2);
    assert_eq!(decoded, sample);

    // 原始小端 BLOB 编解码往返
    let blob = encode_raw_fingerprint(&sample);
    assert_eq!(decode_raw_fingerprint(&blob), sample);

    // 非法输入返回 None 而不 panic
    assert!(decompress_chromaprint_base64("").is_none());
    assert!(decompress_chromaprint_base64("!!!invalid!!!").is_none());
}

/// 在临时路径写入一段确定性多谐波立体声 PCM WAV（用于端到端验证 Chromaprint 跨采样率与片头偏移鲁棒性）。
fn write_synthetic_wav(
    path: &Path,
    sample_rate: u32,
    duration_secs: f64,
    leading_silence_secs: f64,
    melody_seed: f64,
) {
    let channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let silence_frames = (sample_rate as f64 * leading_silence_secs) as usize;
    let music_frames = (sample_rate as f64 * duration_secs) as usize;
    let total_frames = silence_frames + music_frames;
    let data_bytes = (total_frames * usize::from(channels) * 2) as u32;

    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36u32 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * u32::from(channels) * 2;
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&(channels * 2).to_le_bytes());
    buf.extend_from_slice(&bits_per_sample.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());

    for _ in 0..(silence_frames * usize::from(channels)) {
        buf.extend_from_slice(&0i16.to_le_bytes());
    }
    // 构造随时间变化的和弦进行，产生丰富频谱特征供 Chromaprint 提取
    let chord_freqs: [[f64; 3]; 4] = [
        [
            261.63 * melody_seed,
            329.63 * melody_seed,
            392.00 * melody_seed,
        ],
        [
            293.66 * melody_seed,
            349.23 * melody_seed,
            440.00 * melody_seed,
        ],
        [
            329.63 * melody_seed,
            392.00 * melody_seed,
            493.88 * melody_seed,
        ],
        [
            220.00 * melody_seed,
            261.63 * melody_seed,
            329.63 * melody_seed,
        ],
    ];
    for frame in 0..music_frames {
        let t = frame as f64 / f64::from(sample_rate);
        let chord = chord_freqs[((t / 1.5) as usize) % chord_freqs.len()];
        let env = 0.7 + 0.3 * (std::f64::consts::TAU * 2.0 * t).sin();
        let raw = ((std::f64::consts::TAU * chord[0] * t).sin() * 0.45
            + (std::f64::consts::TAU * chord[1] * t).sin() * 0.35
            + (std::f64::consts::TAU * chord[2] * t).sin() * 0.20)
            * env;
        let s_l = (raw.clamp(-1.0, 1.0) * 28000.0) as i16;
        let s_r = ((raw * 0.95).clamp(-1.0, 1.0) * 28000.0) as i16;
        buf.extend_from_slice(&s_l.to_le_bytes());
        buf.extend_from_slice(&s_r.to_le_bytes());
    }
    std::fs::write(path, buf).unwrap();
}

#[test]
fn compute_chromaprint_from_synthetic_wav_matches_across_sample_rates_and_offset() {
    let temp = tempfile::tempdir().unwrap();
    let wav_44k = temp.path().join("song_44k.wav");
    let wav_48k_shifted = temp.path().join("song_48k_shifted.wav");
    let wav_other = temp.path().join("other_song.wav");

    write_synthetic_wav(&wav_44k, 44_100, 12.0, 0.0, 1.0);
    // 同一旋律，换 48kHz 采样率且前置 0.35 秒静音
    write_synthetic_wav(&wav_48k_shifted, 48_000, 12.0, 0.35, 1.0);
    // 完全不同音高和声进行
    write_synthetic_wav(&wav_other, 44_100, 12.0, 0.0, 1.37);

    let fp_44k = compute_chromaprint_from_path(&wav_44k).expect("应能解码 44.1kHz WAV");
    let fp_48k = compute_chromaprint_from_path(&wav_48k_shifted).expect("应能解码 48kHz WAV");
    let fp_other = compute_chromaprint_from_path(&wav_other).expect("应能解码对比 WAV");

    assert_eq!(fp_44k.algorithm_version, 2);
    assert!(fp_44k.raw_subfingerprints.len() >= 20);

    // 压缩 base64 往返与原始数组完全一致
    let (ver, unpacked) = decompress_chromaprint_base64(&fp_44k.compressed_base64).unwrap();
    assert_eq!(ver, 2);
    assert_eq!(unpacked, fp_44k.raw_subfingerprints);

    let same_sim =
        compute_fingerprint_similarity(&fp_44k.raw_subfingerprints, &fp_48k.raw_subfingerprints);
    let diff_sim =
        compute_fingerprint_similarity(&fp_44k.raw_subfingerprints, &fp_other.raw_subfingerprints);
    assert!(
        same_sim >= 0.85,
        "同曲不同采样率+片头静音的声学相似度应 >= 0.85，实测 {same_sim}"
    );
    assert!(
        diff_sim < 0.75,
        "不同旋律曲目的声学相似度应 < 0.75，实测 {diff_sim}"
    );
}

#[test]
fn fingerprint_similarity_tolerates_minor_transcode_noise_and_leading_offset() {
    // 构造 120 项伪随机确定性子指纹序列，模拟约 15 秒音频
    let base: Vec<u32> = (0u32..120)
        .map(|i| i.wrapping_mul(2_654_435_761) ^ (i.wrapping_shl(13) + 0x9E37_79B9))
        .collect();

    // 模拟 MP3 转码：前部多出 5 个静音/延迟子指纹，且每项随机翻转 1~2 bit（约 95% 相似）
    let mut shifted_noisy = vec![0u32; 5];
    for (idx, &val) in base.iter().enumerate() {
        let flip = 1u32 << (idx % 31);
        shifted_noisy.push(val ^ flip);
    }

    let sim = compute_fingerprint_similarity(&base, &shifted_noisy);
    assert!(
        sim > 0.94,
        "带 5 帧片头偏移与轻度噪声的同曲相似度应 > 0.94，实测 {sim}"
    );

    // 完全不相关的指纹相似度应接近随机均值 ~0.50
    let unrelated: Vec<u32> = (0u32..120)
        .map(|i| (i + 777).wrapping_mul(1_597_334_677) ^ 0xA5A5_5A5A)
        .collect();
    let low_sim = compute_fingerprint_similarity(&base, &unrelated);
    assert!(
        low_sim < 0.65,
        "不同歌曲的随机指纹相似度应 < 0.65，实测 {low_sim}"
    );
}

fn make_candidate(
    song_id: i64,
    title: &str,
    format: &str,
    bitrate: i64,
    audio_hash: Option<&str>,
    fp: Option<Vec<u32>>,
) -> DuplicateCandidateRow {
    DuplicateCandidateRow {
        song_id,
        title: title.to_string(),
        artist: Some("Aimer".to_string()),
        album: Some("daydream".to_string()),
        path: format!("/music/{title}.{format}"),
        relative_path: Some(format!("{title}.{format}")),
        root_id: Some(1),
        root_name: Some("主曲库".to_string()),
        read_only: true,
        format: Some(format.to_string()),
        bitrate: Some(bitrate),
        sample_rate: Some(44100),
        bit_depth: if format == "flac" { Some(16) } else { None },
        channels: Some(2),
        duration_seconds: Some(240.0),
        file_size: if format == "flac" {
            32_000_000
        } else {
            8_000_000
        },
        audio_hash: audio_hash.map(str::to_string),
        has_embedded_artwork: true,
        has_lyrics: format == "flac",
        is_favorite: false,
        rating: 0,
        play_count: 0,
        acoustid_id: None,
        fingerprint_source: fp.as_ref().map(|_| "computed".to_string()),
        raw_subfingerprints: fp,
    }
}

#[test]
fn duplicate_detector_groups_cross_format_and_recommends_lossless_keep() {
    let base: Vec<u32> = (0u32..100)
        .map(|i| i.wrapping_mul(2_246_822_519) ^ 0x1234_5678)
        .collect();
    let noisy: Vec<u32> = base
        .iter()
        .enumerate()
        .map(|(i, &v)| v ^ (1u32 << (i % 32)))
        .collect();
    let other: Vec<u32> = (0u32..100)
        .map(|i| (i + 999).wrapping_mul(3_266_489_917) ^ 0xCAFE_BABE)
        .collect();

    let flac = make_candidate(1, "Kataomoi", "flac", 950, Some("hash-flac"), Some(base));
    let mp3 = make_candidate(
        2,
        "Kataomoi (MP3)",
        "mp3",
        320,
        Some("hash-mp3"),
        Some(noisy),
    );
    let distinct = make_candidate(3, "Ref:rain", "flac", 920, Some("hash-other"), Some(other));

    // 无损评分应显著高于有损 MP3
    let (flac_score, flac_reason) = score_track_quality(&flac);
    let (mp3_score, _) = score_track_quality(&mp3);
    assert!(flac_score > mp3_score);
    assert!(flac_reason.contains("FLAC 无损"));

    let report = detect_duplicates_in_memory(
        &[mp3.clone(), flac.clone(), distinct.clone()],
        &HashSet::new(),
        0.85,
        false,
        None,
    );
    assert_eq!(report.total_groups, 1);
    assert_eq!(report.acoustic_groups, 1);
    assert_eq!(report.groups[0].match_kind, DuplicateMatchKind::Acoustic);
    assert_eq!(report.groups[0].recommended_keep_song_id, 1);
    assert!(report.groups[0].tracks[0].recommended_keep);
    assert_eq!(report.groups[0].tracks[0].song_id, 1);

    // 标记 (1, 2) 忽略后默认不再返回，但 include_dismissed=true 可查回
    let mut dismissed = HashSet::new();
    dismissed.insert((1, 2));
    let hidden = detect_duplicates_in_memory(
        &[mp3.clone(), flac.clone(), distinct.clone()],
        &dismissed,
        0.85,
        false,
        None,
    );
    assert_eq!(hidden.total_groups, 0);

    let shown = detect_duplicates_in_memory(&[mp3, flac, distinct], &dismissed, 0.85, true, None);
    assert_eq!(shown.total_groups, 1);
    assert!(shown.groups[0].dismissed);
}

#[test]
fn inverted_index_3500_songs_completes_fast_with_high_recall() {
    // 模拟 3,500 首各带 400 项子指纹的曲库，埋入 3 组带奇数片头偏移的跨格式重复
    let total = 3_500usize;
    let mut candidates = Vec::with_capacity(total);
    for idx in 0..total {
        let seed = (idx as u32 + 1).wrapping_mul(0x9E37_79B9);
        let fp: Vec<u32> = (0u32..400)
            .map(|p| {
                let mut x = seed ^ p.wrapping_mul(2_246_822_519);
                x ^= x >> 15;
                x = x.wrapping_mul(0x85EB_CA6B);
                x ^ (x >> 13)
            })
            .collect();
        candidates.push(make_candidate(
            (idx + 1) as i64,
            &format!("Track {idx}"),
            "flac",
            920,
            Some(&format!("hash-{idx}")),
            Some(fp),
        ));
    }

    for &(src, dst, shift) in &[(10usize, 1000usize, 3usize), (50, 2000, 5), (120, 3000, 7)] {
        let src_fp = candidates[src].raw_subfingerprints.clone().unwrap();
        let mut dup_fp = vec![0u32; shift];
        for (i, &v) in src_fp.iter().take(400 - shift).enumerate() {
            let flip = (1u32 << (i % 16)) | (1u32 << (16 + (i % 16)));
            dup_fp.push(v ^ flip);
        }
        candidates[dst].format = Some("mp3".to_string());
        candidates[dst].bitrate = Some(320);
        candidates[dst].raw_subfingerprints = Some(dup_fp);
    }

    let started = std::time::Instant::now();
    let report = detect_duplicates_in_memory(&candidates, &HashSet::new(), 0.90, false, None);
    let elapsed = started.elapsed();

    assert_eq!(
        report.total_groups, 3,
        "3,500 首库中应准确召回全部 3 组跨格式重复，实测 {} 组",
        report.total_groups
    );
    assert!(
        elapsed.as_secs_f64() < 5.0,
        "3,500 首查重应远快于旧算法，实测 {:?}",
        elapsed
    );
}

#[test]
fn conflict_copy_filename_penalty_prefers_clean_original_for_exact_duplicates() {
    assert!(is_conflict_copy_filename(
        "AbsoluteMusic/You - Approaching Nirvana.1.flac"
    ));
    assert!(is_conflict_copy_filename("/music/Track.2.mp3"));
    assert!(is_conflict_copy_filename("/music/Track (1).flac"));
    assert!(is_conflict_copy_filename("/music/Track（2）.flac"));
    assert!(is_conflict_copy_filename("/music/Track - Copy.mp3"));
    assert!(is_conflict_copy_filename("/music/Track - 副本.flac"));

    // 正常版本号与编号不应误判
    assert!(!is_conflict_copy_filename(
        "Album/Blocking the Sky/03 You.flac"
    ));
    assert!(!is_conflict_copy_filename("/music/Song 2.0.flac"));
    assert!(!is_conflict_copy_filename("/music/Song Ver.1.flac"));
    assert!(!is_conflict_copy_filename("/music/Suite Op.1.flac"));
    assert!(!is_conflict_copy_filename("/music/Story Pt.2.flac"));

    // 完全一致的两个 FLAC：即使 .1 版本 song_id 更小、文件略大且多带歌词，依然推荐保留不带 .1 的规范主文件
    let mut copy_dot1 = make_candidate(1, "You", "flac", 882, Some("same-hash"), None);
    copy_dot1.path = "/music/AbsoluteMusic/You - Approaching Nirvana.1.flac".to_string();
    copy_dot1.relative_path = Some("AbsoluteMusic/You - Approaching Nirvana.1.flac".to_string());
    copy_dot1.file_size = 38_000_000;
    copy_dot1.has_lyrics = true;

    let mut clean_orig = make_candidate(2, "You", "flac", 882, Some("same-hash"), None);
    clean_orig.path = "/music/AbsoluteMusic/You - Approaching Nirvana.flac".to_string();
    clean_orig.relative_path = Some("AbsoluteMusic/You - Approaching Nirvana.flac".to_string());
    clean_orig.file_size = 37_900_000;
    clean_orig.has_lyrics = false;

    let report = detect_duplicates_in_memory(
        &[copy_dot1.clone(), clean_orig],
        &HashSet::new(),
        0.90,
        false,
        None,
    );
    assert_eq!(report.total_groups, 1);
    assert_eq!(report.groups[0].recommended_keep_song_id, 2);
    assert!(report.groups[0].tracks[0].recommended_keep);
    assert_eq!(report.groups[0].tracks[0].song_id, 2);
    assert!(
        report.groups[0].tracks[1]
            .keep_reason
            .contains("疑似冲突副本命名")
    );

    // 但无损 .1 对比低码率有损 MP3 时，无损音质依然优先
    let low_mp3 = make_candidate(3, "You", "mp3", 128, None, None);
    let (lossless_copy_score, _) = score_track_quality(&copy_dot1);
    let (low_mp3_score, _) = score_track_quality(&low_mp3);
    assert!(lossless_copy_score > low_mp3_score);
}
