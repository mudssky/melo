use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, Stream, StreamConfig, SupportedStreamConfig};
use ringbuf::HeapCons;
use ringbuf::traits::Consumer;
use serde::{Deserialize, Serialize};

use crate::error::{AudioEngineError, AudioEngineResult};
use crate::meter::SpectrumTapProducer;

/// 可选输出设备信息（供设置页与 CLI/MCP 枚举声卡）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
pub struct AudioOutputDeviceInfo {
    /// 稳定设备 ID（优先使用 `cpal 0.18` `DeviceId`）。
    pub id: String,
    /// 人类可读设备名称。
    pub name: String,
    /// 是否为当前系统默认输出设备。
    pub is_default: bool,
    /// 该设备支持的常见采样率列表（Hz）。
    pub supported_sample_rates: Vec<u32>,
}

/// 音频输出流协商结果。
pub struct OpenedAudioOutput {
    /// 底层活跃的 `cpal::Stream`（Drop 即停止输出）。
    pub stream: Stream,
    /// 实际打开的硬件采样率（Hz）。
    pub sample_rate: u32,
    /// 实际打开的声道数。
    pub channels: u16,
    /// 实际使用的设备名称。
    pub device_name: String,
    /// 是否进入独占/Bit-Perfect 旁路模式（旁路软件音量与重采样）。
    pub exclusive_active: bool,
}

/// 实时音频回调共享控制状态（全部为无锁原子字段）。
pub struct AudioCallbackState {
    pub paused: AtomicBool,
    pub volume_bits: AtomicU32,
    pub exclusive_bypass_volume: AtomicBool,
    pub played_frames: AtomicU64,
    pub decoder_finished: AtomicBool,
    pub playback_drained: AtomicBool,
    pub(crate) flush_requested: AtomicBool,
    pub(crate) device_failed: AtomicBool,
}

impl AudioCallbackState {
    /// 创建回调控制状态。
    pub fn new(volume_factor: f32, exclusive: bool) -> Self {
        Self {
            paused: AtomicBool::new(false),
            volume_bits: AtomicU32::new(volume_factor.clamp(0.0, 1.0).to_bits()),
            exclusive_bypass_volume: AtomicBool::new(exclusive),
            played_frames: AtomicU64::new(0),
            decoder_finished: AtomicBool::new(false),
            playback_drained: AtomicBool::new(false),
            flush_requested: AtomicBool::new(false),
            device_failed: AtomicBool::new(false),
        }
    }

    /// 设置音量系数（独占 Bit-Perfect 模式下将被旁路以保证比特直出）。
    pub fn set_volume(&self, factor: f32) {
        self.volume_bits
            .store(factor.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// 读取当前有效增益系数。
    #[inline]
    pub fn effective_gain(&self) -> f32 {
        let gain = f32::from_bits(self.volume_bits.load(Ordering::Relaxed));
        if gain > 0.0 && self.exclusive_bypass_volume.load(Ordering::Relaxed) {
            1.0
        } else {
            gain
        }
    }

    /// 返回底层 `cpal` 音频输出流是否已触发不可继续的故障（如休眠唤醒、耳机拔出或蓝牙断连）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：输出流已失效返回 `true`
    #[inline]
    pub fn has_output_fault(&self) -> bool {
        self.device_failed.load(Ordering::Acquire)
    }

    /// 标记底层音频输出流已失效（仅由 `cpal` 错误回调或单元测试调用，全程无锁）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    #[inline]
    pub fn mark_output_fault(&self) {
        self.device_failed.store(true, Ordering::Release);
    }

    // 只有消费者能推进读指针。确认前生产者不得写新位置的样本；暂停期间也必须响应。
    pub(crate) fn flush_if_requested(&self, consumer: &mut HeapCons<f32>) -> bool {
        if !self.flush_requested.load(Ordering::Acquire) {
            return false;
        }
        consumer.clear();
        self.played_frames.store(0, Ordering::Relaxed);
        self.playback_drained.store(false, Ordering::Relaxed);
        self.flush_requested.store(false, Ordering::Release);
        true
    }
}

/// 枚举当前主机所有可用的音频输出设备；无声卡环境优雅返回空列表。
pub fn list_output_devices() -> Vec<AudioOutputDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|dev| dev.description().ok())
        .map(|desc| desc.name().to_string());

    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };

    let standard_rates = [44_100u32, 48_000, 88_200, 96_000, 176_400, 192_000];
    let mut out = Vec::new();
    for device in devices {
        let name = device
            .description()
            .map(|desc| desc.name().to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let id = device
            .id()
            .map(|id| id.to_string())
            .unwrap_or_else(|_| name.clone());
        let is_default = default_name.as_deref() == Some(name.as_str());
        let mut supported_sample_rates = Vec::new();
        if let Ok(configs) = device.supported_output_configs() {
            let ranges: Vec<_> = configs.collect();
            for &rate in &standard_rates {
                if ranges.iter().any(|r| r.contains_rate(rate)) {
                    supported_sample_rates.push(rate);
                }
            }
        }
        out.push(AudioOutputDeviceInfo {
            id,
            name,
            is_default,
            supported_sample_rates,
        });
    }
    out
}

/// 按名称或 ID 查找目标输出设备，未指定时返回默认设备。
fn select_output_device(preferred: Option<&str>) -> AudioEngineResult<(Device, String)> {
    let host = cpal::default_host();
    if let Some(target) = preferred.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(devices) = host.output_devices()
    {
        for device in devices {
            let name = device
                .description()
                .map(|d| d.name().to_string())
                .unwrap_or_default();
            let id = device.id().map(|id| id.to_string()).unwrap_or_default();
            if name == target || id == target {
                return Ok((device, name));
            }
        }
    }

    let device = host
        .default_output_device()
        .ok_or_else(|| AudioEngineError::Output("no_audio_output_device_available".to_string()))?;
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "default".to_string());
    Ok((device, name))
}

/// 协商最匹配的输出流配置：独占模式优先精准匹配音轨采样率，共享模式优先系统默认配置。
fn negotiate_stream_config(
    device: &Device,
    desired_rate: u32,
    desired_channels: u16,
    exclusive: bool,
) -> AudioEngineResult<SupportedStreamConfig> {
    if let Ok(configs) = device.supported_output_configs() {
        let mut candidates: Vec<SupportedStreamConfig> = Vec::new();
        for range in configs {
            if range.channels() != desired_channels
                || !matches!(
                    range.sample_format(),
                    SampleFormat::F32
                        | SampleFormat::I24
                        | SampleFormat::I32
                        | SampleFormat::I16
                        | SampleFormat::U16
                )
            {
                continue;
            }
            if let Some(exact) = range.try_with_sample_rate(desired_rate) {
                candidates.push(exact);
            }
        }
        // 独占或同频直出优先选择 F32 / I24 / I16，避免不必要量化损失。
        if exclusive || !candidates.is_empty() {
            candidates.sort_by_key(|cfg| match cfg.sample_format() {
                SampleFormat::F32 => 0,
                SampleFormat::I24 => 1,
                SampleFormat::I32 => 2,
                SampleFormat::I16 => 3,
                _ => 4,
            });
            if let Some(best) = candidates.into_iter().next() {
                return Ok(best);
            }
        }
    }

    device
        .default_output_config()
        .map_err(|err| AudioEngineError::Output(format!("default_output_config_failed: {err}")))
}

/// 打开 `cpal` 实时音频输出流，实时回调仅从无锁 SPSC `ringbuf` 读取样本（零锁、零 I/O、零分配）。
pub fn open_cpal_output(
    preferred_device: Option<&str>,
    desired_rate: u32,
    desired_channels: u16,
    exclusive_mode: bool,
    consumer: HeapCons<f32>,
    cb_state: Arc<AudioCallbackState>,
) -> AudioEngineResult<OpenedAudioOutput> {
    open_cpal_output_with_tap(
        preferred_device,
        desired_rate,
        desired_channels,
        exclusive_mode,
        consumer,
        cb_state,
        None,
    )
}

/// 打开带可选无锁实时 PCM 频谱抽头的 `cpal` 音频输出流。
///
/// 实时回调在抽头激活时将实际输出的声道帧无锁下混至单声道并推入 SPSC 缓冲（零锁、零分配）；
/// 无订阅者时仅执行一次 `Relaxed` 原子读取即跳过，不增加音频线程开销。
///
/// # 参数
/// - `preferred_device`：期望输出设备名称或 ID（`None` 表示系统默认设备）
/// - `desired_rate`：期望采样率（Hz）
/// - `desired_channels`：期望声道数
/// - `exclusive_mode`：是否偏好独占模式
/// - `consumer`：播放主链路无锁 SPSC 消费端
/// - `cb_state`：实时回调共享原子控制状态
/// - `tap_producer`：可选无锁 PCM 频谱抽头写入端
///
/// # 返回值
/// - `AudioEngineResult<OpenedAudioOutput>`：成功打开的输出流与协商参数
pub fn open_cpal_output_with_tap(
    preferred_device: Option<&str>,
    desired_rate: u32,
    desired_channels: u16,
    exclusive_mode: bool,
    consumer: HeapCons<f32>,
    cb_state: Arc<AudioCallbackState>,
    tap_producer: Option<SpectrumTapProducer>,
) -> AudioEngineResult<OpenedAudioOutput> {
    let (device, device_name) = select_output_device(preferred_device)?;
    let supported =
        negotiate_stream_config(&device, desired_rate, desired_channels, exclusive_mode)?;
    let sample_format = supported.sample_format();
    let sample_rate = supported.sample_rate();
    let channels = supported.channels();
    let config: StreamConfig = supported.into();
    // 该 CPAL 建流路径未申请平台独占权限；同采样率不等价于设备独占。
    let exclusive_active = false;
    cb_state
        .exclusive_bypass_volume
        .store(exclusive_active, Ordering::Relaxed);

    let error_state = Arc::clone(&cb_state);
    let err_fn = move |err: cpal::Error| {
        // CPAL 将自动切换、调度降级和短暂 underrun 也作为事件上报，流仍可继续使用。
        // 回调不写日志或获取锁，只有不可继续的错误才通知解码线程结束会话。
        if !matches!(
            err.kind(),
            cpal::ErrorKind::DeviceChanged
                | cpal::ErrorKind::RealtimeDenied
                | cpal::ErrorKind::Xrun
        ) {
            error_state.mark_output_fault();
        }
    };

    let stream = match sample_format {
        SampleFormat::F32 => build_typed_stream::<f32>(
            &device,
            &config,
            consumer,
            cb_state,
            channels,
            tap_producer,
            err_fn,
        )?,
        SampleFormat::I16 => build_typed_stream::<i16>(
            &device,
            &config,
            consumer,
            cb_state,
            channels,
            tap_producer,
            err_fn,
        )?,
        SampleFormat::I24 => build_typed_stream::<cpal::I24>(
            &device,
            &config,
            consumer,
            cb_state,
            channels,
            tap_producer,
            err_fn,
        )?,
        SampleFormat::I32 => build_typed_stream::<i32>(
            &device,
            &config,
            consumer,
            cb_state,
            channels,
            tap_producer,
            err_fn,
        )?,
        SampleFormat::U16 => build_typed_stream::<u16>(
            &device,
            &config,
            consumer,
            cb_state,
            channels,
            tap_producer,
            err_fn,
        )?,
        other => {
            return Err(AudioEngineError::Output(format!(
                "unsupported_output_sample_format:{other:?}"
            )));
        }
    };

    stream
        .play()
        .map_err(|err| AudioEngineError::Output(format!("cpal_stream_play_failed: {err}")))?;

    Ok(OpenedAudioOutput {
        stream,
        sample_rate,
        channels,
        device_name,
        exclusive_active,
    })
}

/// 构造泛型样本类型的无锁实时输出回调流。
fn build_typed_stream<T>(
    device: &Device,
    config: &StreamConfig,
    mut consumer: HeapCons<f32>,
    cb_state: Arc<AudioCallbackState>,
    channels: u16,
    mut tap_producer: Option<SpectrumTapProducer>,
    err_fn: impl FnMut(cpal::Error) + Send + 'static,
) -> AudioEngineResult<Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let ch = usize::from(channels.max(1));
    let inv_ch = 1.0 / ch as f32;
    device
        .build_output_stream(
            *config,
            move |output: &mut [T], _: &cpal::OutputCallbackInfo| {
                if cb_state.flush_if_requested(&mut consumer)
                    || cb_state.paused.load(Ordering::Relaxed)
                {
                    for sample in output.iter_mut() {
                        *sample = T::EQUILIBRIUM;
                    }
                    if let Some(tap) = tap_producer.as_ref() {
                        tap.clear_levels();
                    }
                    return;
                }

                let gain = cb_state.effective_gain();
                let tap_active = tap_producer.as_ref().is_some_and(|t| t.is_active());
                let mut read_samples = 0usize;
                let mut tap_frames = 0usize;
                let mut peak_l = 0.0f32;
                let mut peak_r = 0.0f32;
                let mut sum_sq_l = 0.0f32;
                let mut sum_sq_r = 0.0f32;

                if tap_active {
                    let mut frame_iter = output.chunks_exact_mut(ch);
                    for frame in &mut frame_iter {
                        let mut frame_read = 0usize;
                        let mut mono_sum = 0.0f32;
                        let mut sample_l = 0.0f32;
                        let mut sample_r = 0.0f32;
                        for (ch_idx, slot) in frame.iter_mut().enumerate() {
                            if let Some(val) = consumer.try_pop() {
                                let raw = if val.is_finite() {
                                    val.clamp(-1.0, 1.0)
                                } else {
                                    0.0
                                };
                                let scaled = (raw * gain).clamp(-1.0, 1.0);
                                *slot = T::from_sample(scaled);
                                read_samples += 1;
                                frame_read += 1;
                                mono_sum += raw;
                                if ch_idx == 0 {
                                    sample_l = raw;
                                    if ch == 1 {
                                        sample_r = raw;
                                    }
                                } else if ch_idx == 1 {
                                    sample_r = raw;
                                }
                            } else {
                                *slot = T::EQUILIBRIUM;
                            }
                        }
                        if frame_read > 0 {
                            let abs_l = sample_l.abs();
                            let abs_r = sample_r.abs();
                            if abs_l > peak_l {
                                peak_l = abs_l;
                            }
                            if abs_r > peak_r {
                                peak_r = abs_r;
                            }
                            sum_sq_l += abs_l * abs_l;
                            sum_sq_r += abs_r * abs_r;
                            tap_frames += 1;
                            if let Some(prod) = tap_producer.as_mut() {
                                prod.push_mono(mono_sum * inv_ch);
                            }
                        }
                    }
                    for slot in frame_iter.into_remainder().iter_mut() {
                        if let Some(val) = consumer.try_pop() {
                            let scaled = (val * gain).clamp(-1.0, 1.0);
                            *slot = T::from_sample(scaled);
                            read_samples += 1;
                        } else {
                            *slot = T::EQUILIBRIUM;
                        }
                    }
                    if let Some(prod) = tap_producer.as_ref() {
                        if tap_frames > 0 {
                            let rms_l = (sum_sq_l / tap_frames as f32).sqrt().clamp(0.0, 1.0);
                            let rms_r = (sum_sq_r / tap_frames as f32).sqrt().clamp(0.0, 1.0);
                            prod.update_levels(rms_l, rms_r, peak_l, peak_r);
                        } else {
                            prod.clear_levels();
                        }
                    }
                } else {
                    for slot in output.iter_mut() {
                        if let Some(val) = consumer.try_pop() {
                            let scaled = (val * gain).clamp(-1.0, 1.0);
                            *slot = T::from_sample(scaled);
                            read_samples += 1;
                        } else {
                            *slot = T::EQUILIBRIUM;
                        }
                    }
                }

                if read_samples > 0 {
                    cb_state
                        .played_frames
                        .fetch_add((read_samples / ch) as u64, Ordering::Relaxed);
                } else if cb_state.decoder_finished.load(Ordering::Acquire) {
                    cb_state.playback_drained.store(true, Ordering::Release);
                }
            },
            err_fn,
            None,
        )
        .map_err(|err| AudioEngineError::Output(format!("build_output_stream_failed: {err}")))
}
