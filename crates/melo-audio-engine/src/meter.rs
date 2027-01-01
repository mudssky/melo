use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use serde::{Deserialize, Serialize};

/// 默认 FFT 变换点数（1024 点 @ 48kHz ≈ 21.3ms 窗口，兼顾低频分辨率与实时响应）。
pub const DEFAULT_FFT_SIZE: usize = 1024;
/// 默认对数频谱柱数量（覆盖约 32Hz..=16kHz 听觉频段）。
pub const DEFAULT_SPECTRUM_BARS: usize = 64;
/// 无锁 SPSC PCM 抽头环形缓冲容量（单声道样本数，48kHz 约 340ms 余量）。
pub const SPECTRUM_TAP_CAPACITY: usize = 16_384;
/// 静音或极小信号时的峰值分贝下限（dBFS）。
pub const MIN_PEAK_DB: f32 = -96.0;

/// 实时音频电平与轻量 16 段频谱能量快照（供桌面端/Web 播放页动效订阅）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
pub struct AudioLevelSnapshot {
    /// 左声道峰值（0.0..=1.0）。
    pub peak_left: f32,
    /// 右声道峰值（0.0..=1.0）。
    pub peak_right: f32,
    /// 左声道 RMS（0.0..=1.0）。
    pub rms_left: f32,
    /// 右声道 RMS（0.0..=1.0）。
    pub rms_right: f32,
    /// 16 段轻量能量柱（0.0..=1.0）。
    pub bands: Vec<f32>,
    /// 当前输出采样率（Hz）。
    pub sample_rate: u32,
    /// 当前是否处于独占 Bit-Perfect 模式。
    pub exclusive: bool,
}

impl Default for AudioLevelSnapshot {
    fn default() -> Self {
        Self {
            peak_left: 0.0,
            peak_right: 0.0,
            rms_left: 0.0,
            rms_right: 0.0,
            bands: vec![0.0; 16],
            sample_rate: 0,
            exclusive: false,
        }
    }
}

/// 按需计算的真实 FFT 频谱与电平帧（供桌面端 Tauri `Channel` 及可视化消费）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpectrumFrame {
    /// 对数频带归一化能量柱（`0.0..=1.0`，覆盖约 32Hz..=16kHz）。
    pub bars: Vec<f32>,
    /// 左声道 RMS 电平（`0.0..=1.0`）。
    pub rms_left: f32,
    /// 右声道 RMS 电平（`0.0..=1.0`）。
    pub rms_right: f32,
    /// 窗口峰值分贝（dBFS，`MIN_PEAK_DB..=0.0`）。
    pub peak_db: f32,
    /// 低频段（约 32Hz..=200Hz）综合能量（`0.0..=1.0`）。
    pub bass_energy: f32,
}

impl SpectrumFrame {
    /// 构造指定柱数的静音零帧。
    ///
    /// # 参数
    /// - `bar_count`：频谱柱数量
    ///
    /// # 返回值
    /// - `Self`：全零静音频谱帧
    pub fn silent(bar_count: usize) -> Self {
        Self {
            bars: vec![0.0; bar_count],
            rms_left: 0.0,
            rms_right: 0.0,
            peak_db: MIN_PEAK_DB,
            bass_energy: 0.0,
        }
    }
}

/// 实时音频回调侧使用的无锁 SPSC PCM 抽头写入端（零锁、零堆分配、不阻塞音频主链路）。
pub struct SpectrumTapProducer {
    producer: HeapProd<f32>,
    active: Arc<AtomicBool>,
    rms_left: Arc<AtomicU32>,
    rms_right: Arc<AtomicU32>,
    peak_left: Arc<AtomicU32>,
    peak_right: Arc<AtomicU32>,
}

impl SpectrumTapProducer {
    /// 判断当前是否存在活跃的频谱消费者（单次 `Relaxed` 原子读取）。
    #[inline]
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    /// 向无锁 SPSC 环形缓冲写入单个单声道 PCM 样本（缓冲满时静默丢弃，永不阻塞）。
    ///
    /// # 参数
    /// - `sample`：单声道混合样本（非有限值将被归零并夹紧到 `[-1.0, 1.0]`）
    #[inline]
    pub fn push_mono(&mut self, sample: f32) {
        let sanitized = sanitize_sample(sample);
        let _ = self.producer.try_push(sanitized);
    }

    /// 从交错多声道 PCM 切片无分配下混为单声道并写入抽头，同时刷新实时原子 RMS/Peak。
    ///
    /// 若当前无订阅者（`!is_active()`），直接返回以做到零额外开销。
    ///
    /// # 参数
    /// - `samples`：交错多声道 PCM 切片
    /// - `channels`：声道数（`>= 1`）
    pub fn push_interleaved(&mut self, samples: &[f32], channels: usize) {
        if !self.is_active() || samples.is_empty() || channels == 0 {
            return;
        }
        let frames = samples.len() / channels;
        if frames == 0 {
            return;
        }
        let inv_ch = 1.0 / channels as f32;
        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;
        let mut sum_sq_l = 0.0f32;
        let mut sum_sq_r = 0.0f32;

        for frame in samples.chunks_exact(channels) {
            let l = sanitize_sample(frame[0]);
            let r = if channels > 1 {
                sanitize_sample(frame[1])
            } else {
                l
            };
            let abs_l = l.abs();
            let abs_r = r.abs();
            if abs_l > peak_l {
                peak_l = abs_l;
            }
            if abs_r > peak_r {
                peak_r = abs_r;
            }
            sum_sq_l += abs_l * abs_l;
            sum_sq_r += abs_r * abs_r;

            let mut mono_sum = 0.0f32;
            for &ch_sample in frame {
                mono_sum += sanitize_sample(ch_sample);
            }
            let _ = self.producer.try_push((mono_sum * inv_ch).clamp(-1.0, 1.0));
        }

        let rms_l = (sum_sq_l / frames as f32).sqrt().clamp(0.0, 1.0);
        let rms_r = (sum_sq_r / frames as f32).sqrt().clamp(0.0, 1.0);
        self.update_levels(rms_l, rms_r, peak_l, peak_r);
    }

    /// 原子更新最新实时回调窗口的左右声道 RMS 与峰值电平。
    #[inline]
    pub fn update_levels(&self, rms_left: f32, rms_right: f32, peak_left: f32, peak_right: f32) {
        self.rms_left
            .store(sanitize_unit(rms_left).to_bits(), Ordering::Relaxed);
        self.rms_right
            .store(sanitize_unit(rms_right).to_bits(), Ordering::Relaxed);
        self.peak_left
            .store(sanitize_unit(peak_left).to_bits(), Ordering::Relaxed);
        self.peak_right
            .store(sanitize_unit(peak_right).to_bits(), Ordering::Relaxed);
    }

    /// 在暂停、Seek 冲刷或缓冲枯竭时清零实时回调电平。
    #[inline]
    pub fn clear_levels(&self) {
        self.rms_left.store(0, Ordering::Relaxed);
        self.rms_right.store(0, Ordering::Relaxed);
        self.peak_left.store(0, Ordering::Relaxed);
        self.peak_right.store(0, Ordering::Relaxed);
    }
}

/// 无阻塞原子电平/频谱抽头：更新零堆分配、零锁，不阻塞音频主链路。
pub struct AudioLevelMeter {
    peak_left: AtomicU32,
    peak_right: AtomicU32,
    rms_left: AtomicU32,
    rms_right: AtomicU32,
    bands: [AtomicU32; 16],
    sample_rate: AtomicU32,
    exclusive: AtomicBool,
    tap_active: Arc<AtomicBool>,
    tap_rms_left: Arc<AtomicU32>,
    tap_rms_right: Arc<AtomicU32>,
    tap_peak_left: Arc<AtomicU32>,
    tap_peak_right: Arc<AtomicU32>,
    tap_consumer: Mutex<Option<HeapCons<f32>>>,
}

impl Default for AudioLevelMeter {
    fn default() -> Self {
        Self {
            peak_left: AtomicU32::new(0),
            peak_right: AtomicU32::new(0),
            rms_left: AtomicU32::new(0),
            rms_right: AtomicU32::new(0),
            bands: std::array::from_fn(|_| AtomicU32::new(0)),
            sample_rate: AtomicU32::new(0),
            exclusive: AtomicBool::new(false),
            tap_active: Arc::new(AtomicBool::new(false)),
            tap_rms_left: Arc::new(AtomicU32::new(0)),
            tap_rms_right: Arc::new(AtomicU32::new(0)),
            tap_peak_left: Arc::new(AtomicU32::new(0)),
            tap_peak_right: Arc::new(AtomicU32::new(0)),
            tap_consumer: Mutex::new(None),
        }
    }
}

impl AudioLevelMeter {
    /// 更新音频流元信息。
    pub fn set_stream_info(&self, sample_rate: u32, exclusive: bool) {
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.exclusive.store(exclusive, Ordering::Relaxed);
    }

    /// 读取当前输出采样率（Hz）。
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed)
    }

    /// 为新音频会话创建一对无锁 SPSC PCM 抽头，并将消费端绑定到当前 meter。
    ///
    /// 返回的 [`SpectrumTapProducer`] 交由实时音频回调（或测试供给端）独占持有，
    /// 回调侧全程无锁、无堆分配。
    ///
    /// # 返回值
    /// - `SpectrumTapProducer`：实时音频侧写入句柄
    pub fn create_pcm_tap(&self) -> SpectrumTapProducer {
        let rb = HeapRb::<f32>::new(SPECTRUM_TAP_CAPACITY);
        let (producer, consumer) = rb.split();
        self.reset_tap_levels();
        *self
            .tap_consumer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(consumer);
        SpectrumTapProducer {
            producer,
            active: Arc::clone(&self.tap_active),
            rms_left: Arc::clone(&self.tap_rms_left),
            rms_right: Arc::clone(&self.tap_rms_right),
            peak_left: Arc::clone(&self.tap_peak_left),
            peak_right: Arc::clone(&self.tap_peak_right),
        }
    }

    /// 解除已绑定的 PCM 抽头消费端并清零抽头电平（会话停止时调用）。
    pub fn detach_pcm_tap(&self) {
        *self
            .tap_consumer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        self.reset_tap_levels();
    }

    /// 开关实时 PCM 抽头写入（无频谱订阅或窗口隐藏时关闭以消除无效写入）。
    ///
    /// 切换状态时会顺手排空环形缓冲内的历史残余样本，防止恢复订阅瞬间出现旧帧跳变。
    ///
    /// # 参数
    /// - `active`：`true` 开启实时抽头，`false` 关闭
    pub fn set_spectrum_tap_active(&self, active: bool) {
        self.tap_active.store(active, Ordering::Release);
        let mut guard = self
            .tap_consumer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(cons) = guard.as_mut() {
            cons.clear();
        }
        if !active {
            self.reset_tap_levels();
        }
    }

    /// 查询当前实时 PCM 抽头是否处于激活态。
    pub fn is_spectrum_tap_active(&self) -> bool {
        self.tap_active.load(Ordering::Acquire)
    }

    /// 非阻塞排空当前抽头中全部可用单声道 PCM 样本到 `dst`（供按需 FFT 分析消费）。
    ///
    /// # 参数
    /// - `dst`：调用方复用的目标缓冲区（调用时会先 `clear`）
    ///
    /// # 返回值
    /// - `usize`：本次读取到的单声道样本数
    pub fn drain_pcm_tap_into(&self, dst: &mut Vec<f32>) -> usize {
        dst.clear();
        let mut guard = self
            .tap_consumer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(cons) = guard.as_mut() else {
            return 0;
        };
        let mut count = 0usize;
        while let Some(sample) = cons.try_pop() {
            dst.push(sample);
            count += 1;
        }
        count
    }

    /// 读取当前用于频谱帧的左右声道 RMS 与峰值电平（优先取实时回调抽头，否则回退解码侧电平）。
    ///
    /// # 返回值
    /// - `(f32, f32, f32, f32)`：`(rms_left, rms_right, peak_left, peak_right)`
    pub fn spectrum_levels(&self) -> (f32, f32, f32, f32) {
        let tap_rms_l = sanitize_unit(f32::from_bits(self.tap_rms_left.load(Ordering::Relaxed)));
        let tap_rms_r = sanitize_unit(f32::from_bits(self.tap_rms_right.load(Ordering::Relaxed)));
        let tap_peak_l = sanitize_unit(f32::from_bits(self.tap_peak_left.load(Ordering::Relaxed)));
        let tap_peak_r = sanitize_unit(f32::from_bits(self.tap_peak_right.load(Ordering::Relaxed)));
        if tap_peak_l > 0.0 || tap_peak_r > 0.0 || tap_rms_l > 0.0 || tap_rms_r > 0.0 {
            return (tap_rms_l, tap_rms_r, tap_peak_l, tap_peak_r);
        }
        (
            sanitize_unit(f32::from_bits(self.rms_left.load(Ordering::Relaxed))),
            sanitize_unit(f32::from_bits(self.rms_right.load(Ordering::Relaxed))),
            sanitize_unit(f32::from_bits(self.peak_left.load(Ordering::Relaxed))),
            sanitize_unit(f32::from_bits(self.peak_right.load(Ordering::Relaxed))),
        )
    }

    /// 根据一段交错 PCM 样本刷新电平与 16 段轻量能量包络（O(N) 零分配）。
    pub fn observe_interleaved(&self, samples: &[f32], channels: usize) {
        if samples.is_empty() || channels == 0 {
            return;
        }
        let frames = samples.len() / channels;
        if frames == 0 {
            return;
        }

        let mut peak_l = 0.0f32;
        let mut peak_r = 0.0f32;
        let mut sum_sq_l = 0.0f32;
        let mut sum_sq_r = 0.0f32;

        for frame in samples.chunks_exact(channels) {
            let l = sanitize_sample(frame[0]).abs();
            let r = if channels > 1 {
                sanitize_sample(frame[1]).abs()
            } else {
                l
            };
            if l > peak_l {
                peak_l = l;
            }
            if r > peak_r {
                peak_r = r;
            }
            sum_sq_l += l * l;
            sum_sq_r += r * r;
        }

        let rms_l = (sum_sq_l / frames as f32).sqrt().clamp(0.0, 1.0);
        let rms_r = (sum_sq_r / frames as f32).sqrt().clamp(0.0, 1.0);

        self.peak_left.store(peak_l.to_bits(), Ordering::Relaxed);
        self.peak_right.store(peak_r.to_bits(), Ordering::Relaxed);
        self.rms_left.store(rms_l.to_bits(), Ordering::Relaxed);
        self.rms_right.store(rms_r.to_bits(), Ordering::Relaxed);

        // 将当前 PCM 窗分为 16 段计算局部能量包络，零分配供前端动效平滑插值。
        let band_step = (frames / 16).max(1);
        for (band_idx, slot) in self.bands.iter().enumerate() {
            let start = band_idx * band_step;
            if start >= frames {
                slot.store(0.0f32.to_bits(), Ordering::Relaxed);
                continue;
            }
            let end = ((band_idx + 1) * band_step).min(frames);
            let mut acc = 0.0f32;
            let count = (end - start).max(1);
            for frame_idx in start..end {
                let base = frame_idx * channels;
                let mono = if channels > 1 {
                    0.5 * (sanitize_sample(samples[base]) + sanitize_sample(samples[base + 1]))
                } else {
                    sanitize_sample(samples[base])
                };
                acc += mono * mono;
            }
            let energy = (acc / count as f32).sqrt().clamp(0.0, 1.0);
            slot.store(energy.to_bits(), Ordering::Relaxed);
        }
    }

    /// 清零电平读数（暂停/停止时调用）。
    pub fn reset(&self) {
        self.peak_left.store(0, Ordering::Relaxed);
        self.peak_right.store(0, Ordering::Relaxed);
        self.rms_left.store(0, Ordering::Relaxed);
        self.rms_right.store(0, Ordering::Relaxed);
        for slot in &self.bands {
            slot.store(0, Ordering::Relaxed);
        }
        self.reset_tap_levels();
    }

    /// 导出当前非阻塞电平快照。
    pub fn snapshot(&self) -> AudioLevelSnapshot {
        AudioLevelSnapshot {
            peak_left: f32::from_bits(self.peak_left.load(Ordering::Relaxed)),
            peak_right: f32::from_bits(self.peak_right.load(Ordering::Relaxed)),
            rms_left: f32::from_bits(self.rms_left.load(Ordering::Relaxed)),
            rms_right: f32::from_bits(self.rms_right.load(Ordering::Relaxed)),
            bands: self
                .bands
                .iter()
                .map(|slot| f32::from_bits(slot.load(Ordering::Relaxed)))
                .collect(),
            sample_rate: self.sample_rate.load(Ordering::Relaxed),
            exclusive: self.exclusive.load(Ordering::Relaxed),
        }
    }

    fn reset_tap_levels(&self) {
        self.tap_rms_left.store(0, Ordering::Relaxed);
        self.tap_rms_right.store(0, Ordering::Relaxed);
        self.tap_peak_left.store(0, Ordering::Relaxed);
        self.tap_peak_right.store(0, Ordering::Relaxed);
    }
}

/// 按需驱动的实数 FFT 频谱分析器（Hann 窗 + `realfft` 前向变换 + 对数听觉频带映射 + 快升慢降弹道阻尼）。
///
/// 设计约束：
/// - 仅在消费者主动调用 `analyze*` 时执行 FFT 运算，无订阅者或窗口隐藏时零 CPU 消耗；
/// - 构造时预分配全部工作缓冲，运行期每次分析零额外堆分配（仅导出 `SpectrumFrame.bars`）；
/// - 对非有限（NaN / Inf）样本做前置清洗并严格夹紧所有输出到 `[0.0, 1.0]` / `[MIN_PEAK_DB, 0.0]`。
pub struct RealFftSpectrumAnalyzer {
    fft_size: usize,
    bar_count: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    window_sum: f32,
    ring: Vec<f32>,
    write_pos: usize,
    input_buf: Vec<f32>,
    spectrum_buf: Vec<Complex<f32>>,
    scratch_buf: Vec<Complex<f32>>,
    smoothed_bars: Vec<f32>,
    smoothed_rms_left: f32,
    smoothed_rms_right: f32,
    smoothed_peak_linear: f32,
    smoothed_bass: f32,
    attack_alpha: f32,
    decay_alpha: f32,
    min_freq_hz: f32,
    max_freq_hz: f32,
    min_db: f32,
    max_db: f32,
}

impl Default for RealFftSpectrumAnalyzer {
    fn default() -> Self {
        Self::new(DEFAULT_FFT_SIZE, DEFAULT_SPECTRUM_BARS)
    }
}

impl RealFftSpectrumAnalyzer {
    /// 创建指定 FFT 点数与对数频段数量的按需频谱分析器。
    ///
    /// # 参数
    /// - `fft_size`：FFT 点数（自动规整为不小于 64 的 2 的幂次，推荐 `512` 或 `1024`）
    /// - `bar_count`：输出对数频谱柱数量（至少 `1`，推荐 `32` 或 `64`）
    ///
    /// # 返回值
    /// - `Self`：预分配全部工作缓冲的频谱分析器实例
    pub fn new(fft_size: usize, bar_count: usize) -> Self {
        let fft_size = fft_size.max(64).next_power_of_two();
        let bar_count = bar_count.max(1);

        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(fft_size);
        let input_buf = fft.make_input_vec();
        let spectrum_buf = fft.make_output_vec();
        let scratch_buf = fft.make_scratch_vec();

        let denom = (fft_size - 1) as f32;
        let window: Vec<f32> = (0..fft_size)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * (i as f32) / denom).cos()))
            .collect();
        let window_sum = window.iter().copied().sum::<f32>().max(1.0);

        Self {
            fft_size,
            bar_count,
            fft,
            window,
            window_sum,
            ring: vec![0.0; fft_size],
            write_pos: 0,
            input_buf,
            spectrum_buf,
            scratch_buf,
            smoothed_bars: vec![0.0; bar_count],
            smoothed_rms_left: 0.0,
            smoothed_rms_right: 0.0,
            smoothed_peak_linear: 0.0,
            smoothed_bass: 0.0,
            attack_alpha: 0.62,
            decay_alpha: 0.22,
            min_freq_hz: 32.0,
            max_freq_hz: 16_000.0,
            min_db: -60.0,
            max_db: 0.0,
        }
    }

    /// 返回当前分析器配置的 FFT 点数。
    pub fn fft_size(&self) -> usize {
        self.fft_size
    }

    /// 返回当前分析器输出的对数频谱柱数量。
    pub fn bar_count(&self) -> usize {
        self.bar_count
    }

    /// 向滑动时域窗口写入新单声道 PCM 样本（O(N) 环形覆写，零堆分配）。
    ///
    /// 若新样本数超过 `fft_size`，仅保留末尾最新的 `fft_size` 个样本以降低视觉延迟。
    ///
    /// # 参数
    /// - `mono_samples`：最新单声道 PCM 样本切片
    pub fn push_samples(&mut self, mono_samples: &[f32]) {
        if mono_samples.is_empty() {
            return;
        }
        let slice = if mono_samples.len() > self.fft_size {
            &mono_samples[mono_samples.len() - self.fft_size..]
        } else {
            mono_samples
        };
        for &sample in slice {
            self.ring[self.write_pos] = sanitize_sample(sample);
            self.write_pos = (self.write_pos + 1) % self.fft_size;
        }
    }

    /// 清零内部滑动时域缓冲与平滑阻尼状态（切歌/Seek/停止时调用）。
    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.write_pos = 0;
        self.smoothed_bars.fill(0.0);
        self.smoothed_rms_left = 0.0;
        self.smoothed_rms_right = 0.0;
        self.smoothed_peak_linear = 0.0;
        self.smoothed_bass = 0.0;
    }

    /// 在暂停或无音频输入期间执行一次平滑衰减步进，输出逐步落底的频谱帧。
    ///
    /// # 返回值
    /// - `SpectrumFrame`：衰减后的频谱帧
    pub fn decay_to_silence(&mut self) -> SpectrumFrame {
        let factor = 1.0 - self.decay_alpha;
        for bar in &mut self.smoothed_bars {
            *bar *= factor;
            if *bar < 1e-4 {
                *bar = 0.0;
            }
        }
        self.smoothed_rms_left *= factor;
        if self.smoothed_rms_left < 1e-4 {
            self.smoothed_rms_left = 0.0;
        }
        self.smoothed_rms_right *= factor;
        if self.smoothed_rms_right < 1e-4 {
            self.smoothed_rms_right = 0.0;
        }
        self.smoothed_peak_linear *= factor;
        if self.smoothed_peak_linear < 1e-4 {
            self.smoothed_peak_linear = 0.0;
        }
        self.smoothed_bass *= factor;
        if self.smoothed_bass < 1e-4 {
            self.smoothed_bass = 0.0;
        }

        SpectrumFrame {
            bars: self.smoothed_bars.clone(),
            rms_left: self.smoothed_rms_left,
            rms_right: self.smoothed_rms_right,
            peak_db: linear_to_dbfs(self.smoothed_peak_linear),
            bass_energy: self.smoothed_bass,
        }
    }

    /// 对当前滑动窗口执行一次 Hann 窗实数 FFT 并映射为归一化对数频谱帧。
    ///
    /// # 参数
    /// - `sample_rate`：当前音频流采样率（Hz，若为 `0` 则回退 `48_000`）
    /// - `rms_left`：左声道瞬时 RMS（`0.0..=1.0`）
    /// - `rms_right`：右声道瞬时 RMS（`0.0..=1.0`）
    /// - `peak_linear`：窗口线性峰值（`0.0..=1.0`）
    ///
    /// # 返回值
    /// - `SpectrumFrame`：经对数频带映射与快升慢降平滑后的频谱帧
    pub fn analyze(
        &mut self,
        sample_rate: u32,
        rms_left: f32,
        rms_right: f32,
        peak_linear: f32,
    ) -> SpectrumFrame {
        let sr = if sample_rate == 0 {
            48_000.0f32
        } else {
            sample_rate as f32
        };

        // 按时间顺序展开环形缓冲并移除直流偏置，防止低频段泄漏。
        let mut mean = 0.0f32;
        for &s in &self.ring {
            mean += s;
        }
        mean /= self.fft_size as f32;

        let tail_len = self.fft_size - self.write_pos;
        for i in 0..tail_len {
            let s = self.ring[self.write_pos + i] - mean;
            self.input_buf[i] = s * self.window[i];
        }
        for i in 0..self.write_pos {
            let idx = tail_len + i;
            let s = self.ring[i] - mean;
            self.input_buf[idx] = s * self.window[idx];
        }

        if self
            .fft
            .process_with_scratch(
                &mut self.input_buf,
                &mut self.spectrum_buf,
                &mut self.scratch_buf,
            )
            .is_err()
        {
            return self.decay_to_silence();
        }

        let max_bin = self.spectrum_buf.len().saturating_sub(1).max(1);
        let nyquist = (sr * 0.5).max(1000.0);
        let f_min = self.min_freq_hz.min(nyquist * 0.25).max(10.0);
        let f_max = self.max_freq_hz.min(nyquist * 0.98).max(f_min * 2.0);
        let freq_ratio = f_max / f_min;
        let bin_hz = sr / self.fft_size as f32;
        let db_span = (self.max_db - self.min_db).max(1.0);
        let norm_scale = 2.0 / self.window_sum;

        let mut bass_sum = 0.0f32;
        let mut bass_count = 0usize;

        for i in 0..self.bar_count {
            let t0 = i as f32 / self.bar_count as f32;
            let t1 = (i + 1) as f32 / self.bar_count as f32;
            let freq_lo = f_min * freq_ratio.powf(t0);
            let freq_hi = f_min * freq_ratio.powf(t1);
            let exact_lo = freq_lo / bin_hz;
            let exact_hi = freq_hi / bin_hz;

            let band_mag = if exact_hi - exact_lo < 1.0 {
                let center = (0.5 * (exact_lo + exact_hi)).clamp(1.0, max_bin as f32);
                let i0 = (center.floor() as usize).clamp(1, max_bin);
                let i1 = (i0 + 1).min(max_bin);
                let frac = center - i0 as f32;
                let m0 = bin_magnitude(self.spectrum_buf[i0], norm_scale);
                let m1 = bin_magnitude(self.spectrum_buf[i1], norm_scale);
                m0 + (m1 - m0) * frac
            } else {
                let lo = (exact_lo.floor() as usize).clamp(1, max_bin);
                let hi = (exact_hi.ceil() as usize).clamp(lo, max_bin);
                let mut peak_mag = 0.0f32;
                let mut sum_mag = 0.0f32;
                let mut count = 0usize;
                for c in &self.spectrum_buf[lo..=hi] {
                    let mag = bin_magnitude(*c, norm_scale);
                    if mag > peak_mag {
                        peak_mag = mag;
                    }
                    sum_mag += mag;
                    count += 1;
                }
                let avg_mag = if count > 0 {
                    sum_mag / count as f32
                } else {
                    0.0
                };
                peak_mag * 0.72 + avg_mag * 0.28
            };

            let db = if band_mag > 1e-6 {
                20.0 * band_mag.log10()
            } else {
                self.min_db
            };
            let target = sanitize_unit((db - self.min_db) / db_span);
            let prev = self.smoothed_bars[i];
            let alpha = if target > prev {
                self.attack_alpha
            } else {
                self.decay_alpha
            };
            let next = sanitize_unit(prev + (target - prev) * alpha);
            let final_val = if next < 1e-4 { 0.0 } else { next };
            self.smoothed_bars[i] = final_val;

            let center_hz = 0.5 * (freq_lo + freq_hi);
            if center_hz <= 200.0 {
                bass_sum += final_val;
                bass_count += 1;
            }
        }

        let target_rms_l = sanitize_unit(rms_left);
        let target_rms_r = sanitize_unit(rms_right);
        self.smoothed_rms_left = smooth_ballistic(
            self.smoothed_rms_left,
            target_rms_l,
            self.attack_alpha,
            self.decay_alpha,
        );
        self.smoothed_rms_right = smooth_ballistic(
            self.smoothed_rms_right,
            target_rms_r,
            self.attack_alpha,
            self.decay_alpha,
        );

        self.smoothed_peak_linear = smooth_ballistic(
            self.smoothed_peak_linear,
            sanitize_unit(peak_linear),
            self.attack_alpha,
            self.decay_alpha,
        );

        let target_bass = if bass_count > 0 {
            sanitize_unit(bass_sum / bass_count as f32)
        } else {
            0.0
        };
        self.smoothed_bass = smooth_ballistic(
            self.smoothed_bass,
            target_bass,
            self.attack_alpha,
            self.decay_alpha,
        );

        SpectrumFrame {
            bars: self.smoothed_bars.clone(),
            rms_left: self.smoothed_rms_left,
            rms_right: self.smoothed_rms_right,
            peak_db: linear_to_dbfs(self.smoothed_peak_linear),
            bass_energy: self.smoothed_bass,
        }
    }

    /// 直接从 [`AudioLevelMeter`] 的无锁 PCM 抽头排空样本并按需产出最新频谱帧。
    ///
    /// 若本次排空读取到新样本，则推进滑动窗口并执行 FFT；若未读到新样本但电平已归零，
    /// 则执行平滑衰减落底，避免视觉残留。
    ///
    /// # 参数
    /// - `meter`：共享音频电平与 PCM 抽头容器
    /// - `scratch_pcm`：调用方复用的单声道临时缓冲，避免循环内重复分配
    ///
    /// # 返回值
    /// - `SpectrumFrame`：最新频谱与响度帧
    pub fn analyze_from_meter(
        &mut self,
        meter: &AudioLevelMeter,
        scratch_pcm: &mut Vec<f32>,
    ) -> SpectrumFrame {
        let drained = meter.drain_pcm_tap_into(scratch_pcm);
        let (rms_l, rms_r, peak_l, peak_r) = meter.spectrum_levels();
        let peak_linear = peak_l.max(peak_r);
        if drained > 0 {
            self.push_samples(scratch_pcm);
            return self.analyze(meter.sample_rate(), rms_l, rms_r, peak_linear);
        }
        if peak_linear <= 1e-6 && rms_l <= 1e-6 && rms_r <= 1e-6 {
            return self.decay_to_silence();
        }
        self.analyze(meter.sample_rate(), rms_l, rms_r, peak_linear)
    }
}

#[inline]
fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn sanitize_unit(val: f32) -> f32 {
    if val.is_finite() {
        val.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn bin_magnitude(c: Complex<f32>, norm_scale: f32) -> f32 {
    let mag = (c.re * c.re + c.im * c.im).sqrt() * norm_scale;
    if mag.is_finite() { mag.max(0.0) } else { 0.0 }
}

#[inline]
fn smooth_ballistic(prev: f32, target: f32, attack_alpha: f32, decay_alpha: f32) -> f32 {
    let alpha = if target > prev {
        attack_alpha
    } else {
        decay_alpha
    };
    let next = sanitize_unit(prev + (target - prev) * alpha);
    if next < 1e-4 { 0.0 } else { next }
}

#[inline]
fn linear_to_dbfs(linear: f32) -> f32 {
    let clamped = sanitize_unit(linear);
    if clamped <= 1e-6 {
        MIN_PEAK_DB
    } else {
        (20.0 * clamped.log10()).clamp(MIN_PEAK_DB, 0.0)
    }
}

#[cfg(test)]
mod tests;
