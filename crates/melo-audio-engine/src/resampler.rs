use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

use crate::error::{AudioEngineError, AudioEngineResult};

/// 后台解码线程使用的高精度采样率转换器。
///
/// - 源采样率与目标设备采样率一致时直接零拷贝透传（Bit-Perfect）；
/// - 不一致时使用 `rubato 5.2` 同步 FFT 滤波器做抗混叠高精度重采样。
pub struct PcmResampler {
    source_rate: u32,
    target_rate: u32,
    channels: usize,
    chunk_frames: usize,
    resampler: Option<Fft<f32>>,
    pending_in: Vec<f32>,
    out_buf: Vec<f32>,
}

impl PcmResampler {
    /// 构造采样率转换器。
    ///
    /// # 参数
    /// - `source_rate`：音轨源采样率（Hz）
    /// - `target_rate`：输出设备目标采样率（Hz）
    /// - `channels`：声道数
    ///
    /// # 返回值
    /// - `AudioEngineResult<Self>`：构造完成的转换器
    pub fn new(source_rate: u32, target_rate: u32, channels: usize) -> AudioEngineResult<Self> {
        let channels = channels.max(1);
        if source_rate == 0 || target_rate == 0 {
            return Err(AudioEngineError::Resample(
                "invalid_sample_rate".to_string(),
            ));
        }

        if source_rate == target_rate {
            return Ok(Self {
                source_rate,
                target_rate,
                channels,
                chunk_frames: 0,
                resampler: None,
                pending_in: Vec::new(),
                out_buf: Vec::new(),
            });
        }

        let chunk_frames = 1024usize;
        let resampler = Fft::<f32>::new(
            source_rate as usize,
            target_rate as usize,
            chunk_frames,
            channels,
            FixedSync::Input,
        )
        .map_err(|err| AudioEngineError::Resample(format!("resampler_init_failed: {err}")))?;

        let max_out_frames = resampler.output_frames_max();
        Ok(Self {
            source_rate,
            target_rate,
            channels,
            chunk_frames,
            resampler: Some(resampler),
            pending_in: Vec::with_capacity(chunk_frames * channels * 2),
            out_buf: vec![0.0; max_out_frames * channels],
        })
    }

    /// 是否处于零拷贝透传模式（无需重采样）。
    pub fn is_passthrough(&self) -> bool {
        self.resampler.is_none()
    }

    /// 返回源采样率。
    pub fn source_rate(&self) -> u32 {
        self.source_rate
    }

    /// 返回目标采样率。
    pub fn target_rate(&self) -> u32 {
        self.target_rate
    }

    /// 送入交错 PCM 样本，将转换后的输出追加到 `dst`。
    pub fn process_interleaved(
        &mut self,
        input: &[f32],
        dst: &mut Vec<f32>,
    ) -> AudioEngineResult<()> {
        if input.is_empty() {
            return Ok(());
        }
        let Some(resampler) = self.resampler.as_mut() else {
            dst.extend_from_slice(input);
            return Ok(());
        };

        self.pending_in.extend_from_slice(input);
        let chunk_samples = self.chunk_frames * self.channels;

        while self.pending_in.len() >= chunk_samples {
            let in_slice = &self.pending_in[..chunk_samples];
            let in_adapter = InterleavedSlice::new(in_slice, self.channels, self.chunk_frames)
                .map_err(|err| AudioEngineError::Resample(format!("resample_in_adapter: {err}")))?;

            let out_frames_cap = self.out_buf.len() / self.channels;
            let mut out_adapter =
                InterleavedSlice::new_mut(&mut self.out_buf, self.channels, out_frames_cap)
                    .map_err(|err| {
                        AudioEngineError::Resample(format!("resample_out_adapter: {err}"))
                    })?;

            let (_, produced_frames) = resampler
                .process_into_buffer(&in_adapter, &mut out_adapter, None)
                .map_err(|err| {
                    AudioEngineError::Resample(format!("resample_process_failed: {err}"))
                })?;

            dst.extend_from_slice(&self.out_buf[..produced_frames * self.channels]);
            self.pending_in.drain(..chunk_samples);
        }

        Ok(())
    }

    /// 冲刷曲目尾部不足一个 chunk 的剩余样本（零填充补齐）。
    pub fn flush(&mut self, dst: &mut Vec<f32>) -> AudioEngineResult<()> {
        let Some(resampler) = self.resampler.as_mut() else {
            return Ok(());
        };
        if self.pending_in.is_empty() {
            return Ok(());
        }

        let remaining_frames = self.pending_in.len() / self.channels;
        let chunk_samples = self.chunk_frames * self.channels;
        self.pending_in.resize(chunk_samples, 0.0);

        let in_adapter = InterleavedSlice::new(&self.pending_in, self.channels, self.chunk_frames)
            .map_err(|err| AudioEngineError::Resample(format!("resample_flush_in: {err}")))?;
        let out_frames_cap = self.out_buf.len() / self.channels;
        let mut out_adapter =
            InterleavedSlice::new_mut(&mut self.out_buf, self.channels, out_frames_cap)
                .map_err(|err| AudioEngineError::Resample(format!("resample_flush_out: {err}")))?;

        let (_, produced_frames) = resampler
            .process_into_buffer(&in_adapter, &mut out_adapter, None)
            .map_err(|err| AudioEngineError::Resample(format!("resample_flush_failed: {err}")))?;

        let expected_frames = ((remaining_frames as f64) * f64::from(self.target_rate)
            / f64::from(self.source_rate))
        .ceil() as usize;
        let emit_frames = produced_frames.min(expected_frames.max(1));
        dst.extend_from_slice(&self.out_buf[..emit_frames * self.channels]);
        self.pending_in.clear();
        Ok(())
    }

    /// Seek 后重置内部缓冲与滤波器状态。
    pub fn reset(&mut self) {
        self.pending_in.clear();
        if let Some(resampler) = self.resampler.as_mut() {
            resampler.reset();
        }
    }
}
