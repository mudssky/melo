use std::f32::consts::PI;

use super::{
    AudioLevelMeter, DEFAULT_FFT_SIZE, DEFAULT_SPECTRUM_BARS, MIN_PEAK_DB, RealFftSpectrumAnalyzer,
    SpectrumFrame,
};

fn generate_sine(freq_hz: f32, sample_rate: u32, len: usize, amplitude: f32) -> Vec<f32> {
    let sr = sample_rate as f32;
    (0..len)
        .map(|i| amplitude * (2.0 * PI * freq_hz * (i as f32) / sr).sin())
        .collect()
}

fn peak_bar_index(bars: &[f32]) -> (usize, f32) {
    bars.iter()
        .enumerate()
        .fold((0usize, -1.0f32), |(best_i, best_v), (i, &v)| {
            if v > best_v { (i, v) } else { (best_i, best_v) }
        })
}

fn expected_log_bar_index(freq_hz: f32, bar_count: usize) -> usize {
    let f_min = 32.0f32;
    let f_max = 16_000.0f32;
    let ratio = (freq_hz / f_min).ln() / (f_max / f_min).ln();
    ((ratio * bar_count as f32).floor() as usize).min(bar_count - 1)
}

#[test]
fn pure_sine_waves_peak_in_expected_logarithmic_bands() {
    let sample_rate = 48_000u32;
    let bar_count = DEFAULT_SPECTRUM_BARS;

    // 440Hz 正弦波应精准落在中低频对数段
    let mut analyzer_low = RealFftSpectrumAnalyzer::new(DEFAULT_FFT_SIZE, bar_count);
    let sine_440 = generate_sine(440.0, sample_rate, DEFAULT_FFT_SIZE, 0.7);
    let mut frame_440 = SpectrumFrame::silent(bar_count);
    for _ in 0..4 {
        analyzer_low.push_samples(&sine_440);
        frame_440 = analyzer_low.analyze(sample_rate, 0.5, 0.5, 0.7);
    }
    let (idx_440, val_440) = peak_bar_index(&frame_440.bars);
    let expected_440 = expected_log_bar_index(440.0, bar_count);
    assert!(
        idx_440.abs_diff(expected_440) <= 2,
        "440Hz peak bar {idx_440} should be within ±2 of expected {expected_440}"
    );
    assert!(
        val_440 > 0.65,
        "440Hz peak magnitude should be prominent, got {val_440}"
    );

    // 4kHz 正弦波应精准落在高频对数段，且明显高于 440Hz 所在频段
    let mut analyzer_high = RealFftSpectrumAnalyzer::new(DEFAULT_FFT_SIZE, bar_count);
    let sine_4k = generate_sine(4_000.0, sample_rate, DEFAULT_FFT_SIZE, 0.7);
    let mut frame_4k = SpectrumFrame::silent(bar_count);
    for _ in 0..4 {
        analyzer_high.push_samples(&sine_4k);
        frame_4k = analyzer_high.analyze(sample_rate, 0.5, 0.5, 0.7);
    }
    let (idx_4k, val_4k) = peak_bar_index(&frame_4k.bars);
    let expected_4k = expected_log_bar_index(4_000.0, bar_count);
    assert!(
        idx_4k.abs_diff(expected_4k) <= 2,
        "4kHz peak bar {idx_4k} should be within ±2 of expected {expected_4k}"
    );
    assert!(
        val_4k > 0.65,
        "4kHz peak magnitude should be prominent, got {val_4k}"
    );
    assert!(
        idx_4k > idx_440 + 15,
        "4kHz band ({idx_4k}) must sit significantly above 440Hz band ({idx_440})"
    );

    // 80Hz 低音应产生明显 bass_energy，而 4kHz 高频低音能量接近 0
    let mut analyzer_bass = RealFftSpectrumAnalyzer::new(DEFAULT_FFT_SIZE, bar_count);
    let sine_80 = generate_sine(80.0, sample_rate, DEFAULT_FFT_SIZE, 0.8);
    let mut frame_80 = SpectrumFrame::silent(bar_count);
    for _ in 0..4 {
        analyzer_bass.push_samples(&sine_80);
        frame_80 = analyzer_bass.analyze(sample_rate, 0.56, 0.56, 0.8);
    }
    assert!(
        frame_80.bass_energy > 0.2,
        "80Hz sine should yield noticeable bass_energy, got {}",
        frame_80.bass_energy
    );
    assert!(
        frame_4k.bass_energy < 0.05,
        "4kHz sine should yield near-zero bass_energy, got {}",
        frame_4k.bass_energy
    );
}

#[test]
fn silence_produces_zero_bars_and_floor_peak_db() {
    let mut analyzer = RealFftSpectrumAnalyzer::new(DEFAULT_FFT_SIZE, DEFAULT_SPECTRUM_BARS);
    let silence = vec![0.0f32; DEFAULT_FFT_SIZE];
    analyzer.push_samples(&silence);
    let frame = analyzer.analyze(48_000, 0.0, 0.0, 0.0);

    assert_eq!(frame.bars.len(), DEFAULT_SPECTRUM_BARS);
    assert!(frame.bars.iter().all(|&b| b == 0.0));
    assert_eq!(frame.rms_left, 0.0);
    assert_eq!(frame.rms_right, 0.0);
    assert_eq!(frame.bass_energy, 0.0);
    assert!((frame.peak_db - MIN_PEAK_DB).abs() < 1e-3);
}

#[test]
fn non_finite_and_out_of_range_inputs_are_sanitized_and_clamped() {
    let mut analyzer = RealFftSpectrumAnalyzer::new(512, 32);
    let mut poisoned = vec![0.0f32; 512];
    for (idx, slot) in poisoned.iter_mut().enumerate() {
        *slot = match idx % 6 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            3 => 999.0,
            4 => -999.0,
            _ => 0.25,
        };
    }

    analyzer.push_samples(&poisoned);
    let frame = analyzer.analyze(44_100, f32::NAN, f32::INFINITY, f32::NEG_INFINITY);

    assert_eq!(frame.bars.len(), 32);
    for &bar in &frame.bars {
        assert!(bar.is_finite(), "bar must be finite, got {bar}");
        assert!(
            (0.0..=1.0).contains(&bar),
            "bar must be clamped to [0, 1], got {bar}"
        );
    }
    assert!(frame.rms_left.is_finite() && (0.0..=1.0).contains(&frame.rms_left));
    assert!(frame.rms_right.is_finite() && (0.0..=1.0).contains(&frame.rms_right));
    assert!(frame.bass_energy.is_finite() && (0.0..=1.0).contains(&frame.bass_energy));
    assert!(frame.peak_db.is_finite() && (MIN_PEAK_DB..=0.0).contains(&frame.peak_db));
}

#[test]
fn lock_free_pcm_tap_respects_active_gate_and_decays_on_silence() {
    let meter = AudioLevelMeter::default();
    meter.set_stream_info(48_000, false);
    let mut tap = meter.create_pcm_tap();

    // 默认未订阅（inactive）：push_interleaved 不应写入样本，做到零无效消耗
    assert!(!meter.is_spectrum_tap_active());
    let sine = generate_sine(1_000.0, 48_000, DEFAULT_FFT_SIZE, 0.8);
    let mut stereo = Vec::with_capacity(sine.len() * 2);
    for &s in &sine {
        stereo.push(s);
        stereo.push(s * 0.5);
    }
    tap.push_interleaved(&stereo, 2);
    let mut scratch = Vec::new();
    assert_eq!(meter.drain_pcm_tap_into(&mut scratch), 0);

    // 激活抽头后，交错立体声应下混入无锁 SPSC 缓冲并产出有效 FFT 频谱与左右电平
    meter.set_spectrum_tap_active(true);
    tap.push_interleaved(&stereo, 2);

    let mut analyzer = RealFftSpectrumAnalyzer::new(DEFAULT_FFT_SIZE, 32);
    let frame = analyzer.analyze_from_meter(&meter, &mut scratch);
    assert_eq!(scratch.len(), DEFAULT_FFT_SIZE);
    let (peak_idx, peak_val) = peak_bar_index(&frame.bars);
    let expected_1k = expected_log_bar_index(1_000.0, 32);
    assert!(
        peak_idx.abs_diff(expected_1k) <= 2,
        "1kHz tap peak {peak_idx} should match expected {expected_1k}"
    );
    assert!(peak_val > 0.4);
    assert!(frame.rms_left > frame.rms_right);
    assert!(frame.peak_db > -20.0);

    // 暂停/清零后，连续衰减应平滑归零
    tap.clear_levels();
    meter.reset();
    let mut decayed = frame;
    for _ in 0..48 {
        decayed = analyzer.analyze_from_meter(&meter, &mut scratch);
    }
    assert!(decayed.bars.iter().all(|&b| b == 0.0));
    assert_eq!(decayed.rms_left, 0.0);
    assert_eq!(decayed.rms_right, 0.0);
    assert!((decayed.peak_db - MIN_PEAK_DB).abs() < 0.5);
}
