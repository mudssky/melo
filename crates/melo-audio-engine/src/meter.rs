use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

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

/// 无阻塞原子电平/频谱抽头：更新零堆分配、零锁，不阻塞音频主链路。
pub struct AudioLevelMeter {
    peak_left: AtomicU32,
    peak_right: AtomicU32,
    rms_left: AtomicU32,
    rms_right: AtomicU32,
    bands: [AtomicU32; 16],
    sample_rate: AtomicU32,
    exclusive: AtomicBool,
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
        }
    }
}

impl AudioLevelMeter {
    /// 更新音频流元信息。
    pub fn set_stream_info(&self, sample_rate: u32, exclusive: bool) {
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.exclusive.store(exclusive, Ordering::Relaxed);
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
            let l = frame[0].abs().clamp(0.0, 1.0);
            let r = if channels > 1 {
                frame[1].abs().clamp(0.0, 1.0)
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
                    0.5 * (samples[base] + samples[base + 1])
                } else {
                    samples[base]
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
}
