use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::decoder::SymphoniaTrackDecoder;
use crate::meter::AudioLevelMeter;
use crate::progressive::create_progressive_file_source;
use crate::resampler::PcmResampler;
use crate::{AudioEngine, AudioEngineConfig, remix_channels};

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/full_test.mp3")
}

#[test]
fn symphonia_decoder_decodes_mp3_fixture_and_seeks() {
    let mut decoder = SymphoniaTrackDecoder::open(&fixture_mp3()).unwrap();
    let spec = decoder.spec().clone();
    assert!(spec.sample_rate > 0);
    assert!(spec.channels >= 1);
    assert_eq!(spec.codec, "mp3");

    let mut total_samples = 0usize;
    let mut packets = 0usize;
    while let Some(pcm) = decoder.next_pcm_packet().unwrap() {
        total_samples += pcm.len();
        packets += 1;
        if packets >= 10 {
            break;
        }
    }
    assert!(total_samples > 0);
    assert!(decoder.current_position() > Duration::ZERO);

    let seeked = decoder.seek(Duration::from_millis(500)).unwrap();
    assert!(seeked <= Duration::from_secs(2));
}

#[test]
fn symphonia_decoder_decodes_progressive_file_source_while_streaming() {
    let bytes = std::fs::read(fixture_mp3()).unwrap();
    let total_len = bytes.len() as u64;
    let (source, mut writer) = create_progressive_file_source(Some(total_len)).unwrap();

    let writer_handle = std::thread::spawn(move || {
        for chunk in bytes.chunks(8192) {
            writer.write_chunk(chunk).unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        writer.finish();
    });

    let mut decoder = SymphoniaTrackDecoder::open_media_source(
        Box::new(source),
        PathBuf::from("http://example.local/stream.mp3"),
        Some("mp3"),
    )
    .unwrap();
    assert!(decoder.spec().sample_rate > 0);

    let mut decoded_samples = 0usize;
    let mut packets = 0usize;
    while let Some(pcm) = decoder.next_pcm_packet().unwrap() {
        decoded_samples += pcm.len();
        packets += 1;
        if packets >= 5 {
            break;
        }
    }
    assert!(decoded_samples > 0);

    let seeked = decoder.seek(Duration::from_millis(300)).unwrap();
    assert!(seeked <= Duration::from_secs(2));

    writer_handle.join().unwrap();
}

#[test]
fn symphonia_decoder_skips_oversized_id3v2_tag_over_1mb() {
    let original = std::fs::read(fixture_mp3()).unwrap();
    let payload_len: usize = 1_250_000;
    let mut payload = vec![0x41u8; payload_len];
    // 在超大标签中混入伪造 MP3 帧同步字节，验证启用 id3v2 后会完整跳过标签而非误命中封面数据
    for pos in [64usize, 4096, 512 * 1024, 900 * 1024] {
        payload[pos..pos + 4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
    }

    let encode_syncsafe = |value: usize| -> [u8; 4] {
        [
            ((value >> 21) & 0x7F) as u8,
            ((value >> 14) & 0x7F) as u8,
            ((value >> 7) & 0x7F) as u8,
            (value & 0x7F) as u8,
        ]
    };

    // 构造合规的 ID3v2.4 PRIV 帧（10 字节帧头 + owner\0 + 大体积载荷）
    let mut frame = Vec::with_capacity(10 + 5 + payload_len);
    frame.extend_from_slice(b"PRIV");
    frame.extend_from_slice(&encode_syncsafe(5 + payload_len));
    frame.extend_from_slice(&[0x00, 0x00]);
    frame.extend_from_slice(b"melo\0");
    frame.extend_from_slice(&payload);

    let mut wrapped = Vec::with_capacity(10 + frame.len() + original.len());
    wrapped.extend_from_slice(b"ID3");
    wrapped.extend_from_slice(&[4, 0, 0]);
    wrapped.extend_from_slice(&encode_syncsafe(frame.len()));
    wrapped.extend_from_slice(&frame);
    wrapped.extend_from_slice(&original);

    let dir = tempfile::tempdir().unwrap();
    let mp3_path = dir.path().join("oversized_id3v2_cover.mp3");
    std::fs::write(&mp3_path, wrapped).unwrap();

    let mut decoder = SymphoniaTrackDecoder::open(&mp3_path).unwrap();
    assert!(decoder.spec().sample_rate > 0);
    let mut total_samples = 0usize;
    while let Some(pcm) = decoder.next_pcm_packet().unwrap() {
        total_samples += pcm.len();
        if total_samples > 0 {
            break;
        }
    }
    assert!(total_samples > 0);
}

#[test]
fn resampler_passthrough_and_fft_conversion_work_cleanly() {
    // 1. 同采样率零拷贝透传
    let mut passthrough = PcmResampler::new(48_000, 48_000, 2).unwrap();
    assert!(passthrough.is_passthrough());
    let input = vec![0.25f32; 2048];
    let mut out = Vec::new();
    passthrough.process_interleaved(&input, &mut out).unwrap();
    assert_eq!(out, input);

    // 2. 96kHz Hi-Res -> 48kHz 共享模式高精度重采样
    let mut down = PcmResampler::new(96_000, 48_000, 2).unwrap();
    assert!(!down.is_passthrough());
    let hi_res: Vec<f32> = (0..4096 * 2)
        .map(|i| ((i as f32) * 0.01).sin() * 0.5)
        .collect();
    let mut resampled = Vec::new();
    down.process_interleaved(&hi_res, &mut resampled).unwrap();
    down.flush(&mut resampled).unwrap();
    // 输出帧数应约为输入的一半（允许滤波器延迟误差）
    let out_frames = resampled.len() / 2;
    assert!(
        (1800..=2300).contains(&out_frames),
        "unexpected resampled frames: {out_frames}"
    );
}

#[test]
fn audio_level_meter_computes_peaks_rms_and_bands() {
    let meter = AudioLevelMeter::default();
    meter.set_stream_info(96_000, true);
    let mut samples = Vec::with_capacity(512 * 2);
    for _ in 0..512 {
        samples.push(0.5); // L
        samples.push(-0.25); // R
    }
    meter.observe_interleaved(&samples, 2);
    let snap = meter.snapshot();
    assert!((snap.peak_left - 0.5).abs() < 1e-4);
    assert!((snap.peak_right - 0.25).abs() < 1e-4);
    assert!((snap.rms_left - 0.5).abs() < 1e-4);
    assert!((snap.rms_right - 0.25).abs() < 1e-4);
    assert_eq!(snap.bands.len(), 16);
    assert_eq!(snap.sample_rate, 96_000);
    assert!(snap.exclusive);

    meter.reset();
    assert_eq!(meter.snapshot().peak_left, 0.0);
}

#[test]
fn remix_channels_handles_mono_to_stereo_and_downmix() {
    let mut out = Vec::new();
    remix_channels(&[0.5, -0.5], 1, 2, &mut out);
    assert_eq!(out, vec![0.5, 0.5, -0.5, -0.5]);

    remix_channels(&[0.2, 0.6, -0.4, 0.4], 2, 1, &mut out);
    assert!((out[0] - 0.4).abs() < 1e-5);
    assert!(out[1].abs() < 1e-5);
}

#[test]
fn audio_engine_exposes_runtime_settings() {
    let engine = AudioEngine::new(AudioEngineConfig {
        output_device: Some("DAC-USB".to_string()),
        exclusive_mode: true,
    });
    let status = engine.status();
    assert!(status.exclusive_mode);
    assert_eq!(status.configured_device.as_deref(), Some("DAC-USB"));

    engine.set_exclusive_mode(false);
    engine.set_output_device(None);
    let updated = engine.status();
    assert!(!updated.exclusive_mode);
    assert_eq!(updated.configured_device, None);
}

/// 若本机存在真实曲库 `/mnt/data/MusicLibrary`，验证 FLAC / M4A / MP3 / OGG 全格式纯 Rust 解码。
#[test]
#[ignore = "仅在人工授权后显式运行真实曲库只读验证"]
fn symphonia_decodes_real_music_library_formats_readonly() {
    let root = Path::new("/mnt/data/MusicLibrary");
    if !root.is_dir() {
        return;
    }

    let samples = [
        root.join("VocaloidCN/中华粘土娘 - 洛天依.flac"),
        root.join("VocaloidCN/星之回响 - 纳兰寻风_中V全员翻唱.m4a"),
    ];
    for path in samples {
        if !path.is_file() {
            continue;
        }
        let mut decoder = SymphoniaTrackDecoder::open(&path).unwrap();
        assert!(decoder.spec().sample_rate >= 44_100);
        let first_pcm = decoder.next_pcm_packet().unwrap();
        assert!(
            first_pcm.is_some_and(|buf| !buf.is_empty()),
            "应能解码真实曲库音频: {}",
            path.display()
        );
    }
}

#[test]
fn bypass_gain_respects_explicit_mute() {
    let state = super::output::AudioCallbackState::new(0.5, true);
    assert_eq!(state.effective_gain(), 1.0);
    state.set_volume(0.0);
    assert_eq!(state.effective_gain(), 0.0);
}

#[test]
fn paused_callback_flushes_old_pcm_before_acknowledgement() {
    use ringbuf::traits::{Consumer, Producer, Split};
    use std::sync::atomic::Ordering;
    let state = super::output::AudioCallbackState::new(1.0, false);
    let (mut producer, mut consumer) = ringbuf::HeapRb::<f32>::new(8).split();
    assert_eq!(producer.push_slice(&[0.4; 8]), 8);
    state.paused.store(true, Ordering::Relaxed);
    state.played_frames.store(42, Ordering::Relaxed);
    state.playback_drained.store(true, Ordering::Relaxed);
    state.flush_requested.store(true, Ordering::Release);
    assert!(state.flush_if_requested(&mut consumer));
    assert!(!state.flush_requested.load(Ordering::Acquire));
    assert_eq!(state.played_frames.load(Ordering::Relaxed), 0);
    assert!(!state.playback_drained.load(Ordering::Relaxed));
    assert_eq!(consumer.try_pop(), None);
    producer.try_push(0.2).unwrap();
    assert!(!state.flush_if_requested(&mut consumer));
    assert_eq!(consumer.try_pop(), Some(0.2));
}

#[test]
fn paused_eof_seek_acknowledges_only_after_consumer_flushes() {
    use ringbuf::traits::{Observer, Split};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::Instant;

    let decoder = SymphoniaTrackDecoder::open(&fixture_mp3()).unwrap();
    let rate = decoder.spec().sample_rate;
    let channels = usize::from(decoder.spec().channels);
    let (producer, mut consumer) = ringbuf::HeapRb::<f32>::new(1_000_000).split();
    let (control_tx, control_rx) = mpsc::channel();
    let cb_state = Arc::new(super::output::AudioCallbackState::new(1.0, false));
    let worker = Arc::new(super::ActiveEngineWorker {
        generation: 1,
        control_tx,
        cb_state: cb_state.clone(),
        stop_flag: AtomicBool::new(false),
        output_sample_rate: rate,
        base_position_ms: AtomicU64::new(0),
        runtime_tx: tokio::sync::broadcast::channel(2).0,
    });
    let pump = super::pump::DecodePump {
        decoder,
        resampler: PcmResampler::new(rate, rate, channels).unwrap(),
        producer,
        control_rx,
        worker: worker.clone(),
        meter: Arc::new(AudioLevelMeter::default()),
        active_generation: Arc::new(AtomicU64::new(1)),
        out_channels: channels,
    };
    let thread = std::thread::spawn(move || pump.run());
    let deadline = Instant::now() + Duration::from_secs(3);
    while !cb_state.decoder_finished.load(Ordering::Acquire) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    cb_state.paused.store(true, Ordering::Relaxed);
    let pending = consumer.occupied_len();
    let (reply, result) = mpsc::channel();
    worker
        .control_tx
        .send(super::DecodeControl::Seek {
            target: Duration::ZERO,
            deadline,
            reply,
        })
        .unwrap();
    while !cb_state.flush_requested.load(Ordering::Acquire) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    let no_ack = matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty));
    let flushed = cb_state.flush_if_requested(&mut consumer);
    let ack = result.recv_timeout(Duration::from_secs(1));
    worker.stop_flag.store(true, Ordering::Release);
    thread.join().unwrap();
    assert!(pending > 0);
    assert!(no_ack && flushed);
    assert!(ack.unwrap().is_ok());
    assert!(!cb_state.decoder_finished.load(Ordering::Acquire));
    assert_eq!(consumer.occupied_len(), 0);
}

#[test]
fn output_fault_flag_signals_decode_pump_backend_aborted() {
    use ringbuf::traits::Split;
    use std::sync::atomic::{AtomicBool, AtomicU64};
    use std::sync::{Arc, mpsc};

    let decoder = SymphoniaTrackDecoder::open(&fixture_mp3()).unwrap();
    let rate = decoder.spec().sample_rate;
    let channels = usize::from(decoder.spec().channels);
    let (producer, _consumer) = ringbuf::HeapRb::<f32>::new(4096).split();
    let (control_tx, control_rx) = mpsc::channel();
    let cb_state = Arc::new(super::output::AudioCallbackState::new(1.0, false));
    assert!(!cb_state.has_output_fault());

    let (runtime_tx, mut runtime_rx) = tokio::sync::broadcast::channel(4);
    let worker = Arc::new(super::ActiveEngineWorker {
        generation: 7,
        control_tx,
        cb_state: cb_state.clone(),
        stop_flag: AtomicBool::new(false),
        output_sample_rate: rate,
        base_position_ms: AtomicU64::new(0),
        runtime_tx,
    });
    let pump = super::pump::DecodePump {
        decoder,
        resampler: PcmResampler::new(rate, rate, channels).unwrap(),
        producer,
        control_rx,
        worker,
        meter: Arc::new(AudioLevelMeter::default()),
        active_generation: Arc::new(AtomicU64::new(7)),
        out_channels: channels,
    };
    let handle = std::thread::spawn(move || pump.run());

    cb_state.mark_output_fault();
    assert!(cb_state.has_output_fault());
    handle.join().unwrap();

    let evt = runtime_rx
        .try_recv()
        .expect("expected BackendAborted event");
    assert_eq!(
        evt,
        super::EngineRuntimeEvent::PlaybackStopped {
            generation: 7,
            reason: super::EngineStopReason::BackendAborted,
        }
    );
}
