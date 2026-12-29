use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use ringbuf::traits::{Observer, Producer};

use super::{
    ActiveEngineWorker, AudioLevelMeter, DecodeControl, PcmResampler, SymphoniaTrackDecoder,
    remix_channels,
};
use crate::core::error::MeloError;
use crate::domain::player::runtime::{PlaybackRuntimeEvent, PlaybackStopReason};

/// 纯解码循环不依赖声卡；设备只由外层线程保活。
pub(super) struct DecodePump {
    pub(super) decoder: SymphoniaTrackDecoder,
    pub(super) resampler: PcmResampler,
    pub(super) producer: ringbuf::HeapProd<f32>,
    pub(super) control_rx: mpsc::Receiver<DecodeControl>,
    pub(super) worker: Arc<ActiveEngineWorker>,
    pub(super) meter: Arc<AudioLevelMeter>,
    pub(super) active_generation: Arc<AtomicU64>,
    pub(super) out_channels: usize,
}

impl DecodePump {
    pub(super) fn run(self) {
        let Self {
            mut decoder,
            mut resampler,
            mut producer,
            control_rx,
            worker,
            meter,
            active_generation,
            out_channels,
        } = self;
        let cb_state = &worker.cb_state;
        let stop_flag = &worker.stop_flag;
        let base_position_ms = &worker.base_position_ms;
        let runtime_tx = &worker.runtime_tx;
        let mut current_generation = worker.generation;
        let out_rate = worker.output_sample_rate;
        let mut remixed = Vec::with_capacity(8192);
        let mut resampled_buf = Vec::with_capacity(8192);
        let mut preloaded_next: Option<(PathBuf, u64)> = None;

        // 单一控制循环兼顾等待空间、暂停和等待播完，不能在内层等待时饿死 Seek。
        let mut pending_start = 0;
        let mut eof = false;
        let reason = loop {
            if stop_flag.load(Ordering::Acquire) {
                return;
            }
            if cb_state.device_failed.load(Ordering::Acquire) {
                break PlaybackStopReason::BackendAborted;
            }
            while let Ok(cmd) = control_rx.try_recv() {
                match cmd {
                    DecodeControl::Stop => return,
                    DecodeControl::PreloadNext { path, generation } => {
                        preloaded_next = Some((path, generation));
                    }
                    DecodeControl::Seek {
                        target,
                        deadline,
                        reply,
                    } => {
                        if Instant::now() >= deadline {
                            let _ =
                                reply.send(Err(MeloError::Message("audio_seek_expired".into())));
                            continue;
                        }
                        let actual = match decoder.seek(target) {
                            Ok(actual) => actual,
                            Err(err) => {
                                let _ = reply.send(Err(err));
                                continue;
                            }
                        };
                        cb_state.decoder_finished.store(false, Ordering::Release);
                        cb_state.flush_requested.store(true, Ordering::Release);
                        while cb_state.flush_requested.load(Ordering::Acquire) {
                            if stop_flag.load(Ordering::Acquire) {
                                return;
                            }
                            if Instant::now() >= deadline
                                || cb_state.device_failed.load(Ordering::Acquire)
                            {
                                let _ = reply.send(Err(MeloError::Message(
                                    "audio_seek_flush_failed".into(),
                                )));
                                cb_state.device_failed.store(true, Ordering::Release);
                                break;
                            }
                            thread::sleep(Duration::from_millis(1));
                        }
                        if cb_state.device_failed.load(Ordering::Acquire) {
                            break;
                        }
                        eof = false;
                        pending_start = 0;
                        resampled_buf.clear();
                        resampler.reset();
                        meter.reset();
                        base_position_ms.store(actual.as_millis() as u64, Ordering::Relaxed);
                        let _ = reply.send(Ok(actual));
                    }
                }
            }
            if cb_state.device_failed.load(Ordering::Acquire) {
                break PlaybackStopReason::BackendAborted;
            }
            if cb_state.paused.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            if pending_start < resampled_buf.len() {
                pending_start += producer.push_slice(&resampled_buf[pending_start..]);
                if pending_start < resampled_buf.len() {
                    thread::sleep(Duration::from_millis(5));
                }
                continue;
            }
            if eof {
                if let Some((next_path, next_gen)) = preloaded_next.take()
                    && let Ok(next_decoder) = SymphoniaTrackDecoder::open(&next_path)
                    && let Ok(next_resampler) =
                        PcmResampler::new(next_decoder.spec().sample_rate, out_rate, out_channels)
                {
                    let finished_gen = current_generation;
                    decoder = next_decoder;
                    resampler = next_resampler;
                    current_generation = next_gen;
                    base_position_ms.store(0, Ordering::Relaxed);
                    cb_state.played_frames.store(0, Ordering::Relaxed);
                    cb_state.decoder_finished.store(false, Ordering::Release);
                    cb_state.playback_drained.store(false, Ordering::Release);
                    let _ = runtime_tx.send(PlaybackRuntimeEvent::PlaybackStopped {
                        generation: finished_gen,
                        reason: PlaybackStopReason::NaturalEof,
                    });
                    eof = false;
                    continue;
                }
                cb_state.decoder_finished.store(true, Ordering::Release);
                if cb_state.playback_drained.load(Ordering::Acquire) {
                    break PlaybackStopReason::NaturalEof;
                }
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            if producer.vacant_len() < out_channels * 2048 {
                thread::sleep(Duration::from_millis(8));
                continue;
            }
            pending_start = 0;
            resampled_buf.clear();
            let src_ch = usize::from(decoder.spec().channels.max(1));
            let result = match decoder.next_pcm_packet() {
                Ok(Some(pcm)) => {
                    remix_channels(pcm, src_ch, out_channels, &mut remixed);
                    resampler.process_interleaved(&remixed, &mut resampled_buf)
                }
                Ok(None) => {
                    eof = true;
                    resampler.flush(&mut resampled_buf)
                }
                Err(err) => Err(err),
            };
            if let Err(err) = result {
                tracing::error!(target: "melo::player::audio_engine", error = %err, "audio decode thread aborted");
                break PlaybackStopReason::BackendAborted;
            }
            meter.observe_interleaved(&resampled_buf, out_channels);
        };
        if !stop_flag.load(Ordering::Acquire)
            && active_generation.load(Ordering::SeqCst) == current_generation
        {
            meter.reset();
            let _ = runtime_tx.send(PlaybackRuntimeEvent::PlaybackStopped {
                generation: current_generation,
                reason,
            });
        }
    }
}
