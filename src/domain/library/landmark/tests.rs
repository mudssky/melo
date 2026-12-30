use std::f32::consts::PI;

use super::*;

/// 合成带有多和弦旋律演进的确定性单声道音频，用于模拟真实音乐频谱演化。
fn synth_melodic_track(seed: u64, duration_secs: f64, sample_rate: u32) -> Vec<f32> {
    let total = (duration_secs * f64::from(sample_rate)) as usize;
    let mut samples = Vec::with_capacity(total);
    let step_samples = (0.35 * f64::from(sample_rate)) as usize;
    // 基于不同 seed 构造截然不同的音符与和声进程
    let base_freqs = [
        220.0f32, 246.94, 261.63, 293.66, 329.63, 349.23, 392.00, 440.00, 493.88, 523.25, 587.33,
        659.25, 783.99, 880.00, 1046.50, 1318.51,
    ];
    let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    let num_steps = total.div_ceil(step_samples);
    let mut step_chords = Vec::with_capacity(num_steps);
    for _ in 0..num_steps {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let i1 = ((state >> 33) as usize) % base_freqs.len();
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let i2 = ((state >> 33) as usize) % base_freqs.len();
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let i3 = ((state >> 33) as usize) % base_freqs.len();
        step_chords.push((base_freqs[i1], base_freqs[i2] * 1.5, base_freqs[i3] * 2.0));
    }

    for i in 0..total {
        let step_idx = i / step_samples;
        let local_pos = (i % step_samples) as f32 / (step_samples as f32);
        // 打击乐式起音包络，产生清晰的时频瞬态亮星
        let env = (local_pos * 18.0).min(1.0) * (-local_pos * 2.8).exp();
        let t = (i as f32) / (sample_rate as f32);
        let (f1, f2, f3) = step_chords[step_idx];
        let val = env
            * (0.45 * (2.0 * PI * f1 * t).sin()
                + 0.32 * (2.0 * PI * f2 * t).sin()
                + 0.23 * (2.0 * PI * f3 * t).sin());
        samples.push(val.clamp(-1.0, 1.0));
    }
    samples
}

/// 向音频片段叠加确定性伪随机白噪声（模拟麦克风环境底噪）。
fn add_white_noise(samples: &[f32], noise_amplitude: f32, seed: u64) -> Vec<f32> {
    let mut state = seed;
    samples
        .iter()
        .map(|&s| {
            state = state
                .wrapping_mul(2862933555777941757)
                .wrapping_add(3037000493);
            let unit = (((state >> 32) as u32) as f32 / (u32::MAX as f32)) * 2.0 - 1.0;
            (s + unit * noise_amplitude).clamp(-1.0, 1.0)
        })
        .collect()
}

#[test]
fn encode_and_decode_landmarks_round_trip() {
    let entries = vec![
        LandmarkEntry {
            hash: 0x1234_5678,
            time_frame: 42,
        },
        LandmarkEntry {
            hash: 0x0ABC_DEF0,
            time_frame: 9999,
        },
    ];
    let blob = encode_landmarks(&entries);
    assert_eq!(blob.len(), entries.len() * 6);
    assert_eq!(decode_landmarks(&blob), entries);
}

#[test]
fn landmark_index_matches_mid_song_clip_with_accurate_offset_and_noise_tolerance() {
    let sr = 44_100u32;
    let song_a = synth_melodic_track(101, 28.0, sr);
    let song_b = synth_melodic_track(202, 28.0, sr);
    let song_c = synth_melodic_track(303, 28.0, sr);

    let mut index = LandmarkInvertedIndex::new();
    index.insert_song(1, &compute_landmarks_from_mono_pcm(&song_a, sr));
    index.insert_song(2, &compute_landmarks_from_mono_pcm(&song_b, sr));
    index.insert_song(3, &compute_landmarks_from_mono_pcm(&song_c, sr));
    assert_eq!(index.indexed_songs(), 3);

    // 截取 song_b 从第 12.5 秒开始的 8 秒中段片段，并叠加明显环境白噪声
    let offset_sec = 12.5f64;
    let start_sample = (offset_sec * f64::from(sr)) as usize;
    let clip_samples = (8.0 * f64::from(sr)) as usize;
    let noisy_clip = add_white_noise(
        &song_b[start_sample..start_sample + clip_samples],
        0.08,
        999,
    );

    let query_landmarks = compute_landmarks_from_mono_pcm(&noisy_clip, sr);
    assert!(
        query_landmarks.len() >= 40,
        "查询片段应提取出足够星座图特征，实际={}",
        query_landmarks.len()
    );

    let matches = index.match_landmarks(&query_landmarks, 3);
    assert!(!matches.is_empty(), "带噪中段片段应命中曲库原曲");
    let top = &matches[0];
    assert_eq!(top.song_id, 2, "首位命中应为 song_b (id=2)");
    assert!(
        (top.offset_seconds - offset_sec).abs() < 0.35,
        "时间偏移误差应小于 0.35s，实际={}s，预期={}s",
        top.offset_seconds,
        offset_sec
    );
    assert!(
        top.confidence >= 0.35,
        "命中置信度应足够高，实际={}",
        top.confidence
    );
}

#[test]
fn landmark_index_rejects_unrelated_audio_without_false_positive() {
    let sr = 22_050u32;
    let song_a = synth_melodic_track(11, 20.0, sr);
    let song_b = synth_melodic_track(22, 20.0, sr);
    let unrelated = synth_melodic_track(777, 8.0, sr);

    let mut index = LandmarkInvertedIndex::new();
    index.insert_song(1, &compute_landmarks_from_mono_pcm(&song_a, sr));
    index.insert_song(2, &compute_landmarks_from_mono_pcm(&song_b, sr));

    let query = compute_landmarks_from_mono_pcm(&unrelated, sr);
    let matches = index.match_landmarks(&query, 3);
    assert!(
        matches.is_empty() || matches[0].confidence < 0.35,
        "无关音频不应触发高置信误报: {matches:?}"
    );
}
