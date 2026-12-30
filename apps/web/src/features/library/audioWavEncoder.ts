/** Landmark 星座图识曲推荐的目标单声道采样率（Hz，10 秒 16-bit WAV 仅 ~220 KB）。 */
export const RECOGNIZE_TARGET_SAMPLE_RATE = 11_025

/**
 * 将单声道浮点 PCM 经箱式抗混叠滤波下采样（或线性插值升采样）到目标采样率。
 *
 * # 参数
 * - `samples`：输入单声道浮点样本（范围 `-1.0..=1.0`）
 * - `srcRate`：输入采样率（Hz）
 * - `targetRate`：目标采样率（默认 `11025`）
 *
 * # 返回值
 * - `Float32Array`：重采样后的单声道样本
 */
export function downsampleMonoPcm(
  samples: Float32Array,
  srcRate: number,
  targetRate = RECOGNIZE_TARGET_SAMPLE_RATE,
): Float32Array {
  if (samples.length === 0 || srcRate <= 0 || targetRate <= 0) {
    return new Float32Array(0)
  }
  if (srcRate === targetRate) {
    return new Float32Array(samples)
  }

  const ratio = srcRate / targetRate
  const outLen = Math.floor(samples.length / ratio)
  if (outLen <= 0) {
    return new Float32Array(0)
  }

  const out = new Float32Array(outLen)
  if (ratio > 1) {
    for (let i = 0; i < outLen; i++) {
      const start = Math.min(Math.floor(i * ratio), samples.length - 1)
      const end = Math.min(
        Math.max(start + 1, Math.ceil((i + 1) * ratio)),
        samples.length,
      )
      let sum = 0
      for (let j = start; j < end; j++) {
        sum += samples[j] ?? 0
      }
      out[i] = sum / (end - start)
    }
  } else {
    for (let i = 0; i < outLen; i++) {
      const pos = i * ratio
      const idx = Math.min(Math.floor(pos), samples.length - 1)
      const next = Math.min(idx + 1, samples.length - 1)
      const frac = pos - idx
      out[i] = (samples[idx] ?? 0) * (1 - frac) + (samples[next] ?? 0) * frac
    }
  }
  return out
}

/**
 * 合并多段单声道浮点 PCM 切片为单个连续缓冲区。
 *
 * # 参数
 * - `chunks`：按录制顺序累积的 PCM 块列表
 *
 * # 返回值
 * - `Float32Array`：拼接后的连续 PCM
 */
export function concatFloat32Chunks(
  chunks: readonly Float32Array[],
): Float32Array {
  let total = 0
  for (const chunk of chunks) {
    total += chunk.length
  }
  const merged = new Float32Array(total)
  let offset = 0
  for (const chunk of chunks) {
    merged.set(chunk, offset)
    offset += chunk.length
  }
  return merged
}

/**
 * 计算当前 PCM 块的归一化 RMS 音量电平（`0..1`，供实时识曲声波动画展示）。
 *
 * # 参数
 * - `samples`：输入 PCM 样本
 *
 * # 返回值
 * - `number`：归一化电平（`0..1`）
 */
export function computeRmsLevel(samples: Float32Array): number {
  if (samples.length === 0) return 0
  let sumSq = 0
  for (let i = 0; i < samples.length; i++) {
    const v = samples[i] ?? 0
    sumSq += v * v
  }
  const rms = Math.sqrt(sumSq / samples.length)
  return Math.max(0, Math.min(1, rms * 3.2))
}

/**
 * 将单声道浮点 PCM 编码为标准 RIFF/WAVE 16-bit PCM 二进制字节（可直接被后端 `symphonia` 无损解码）。
 *
 * # 参数
 * - `samples`：单声道浮点 PCM（`-1.0..=1.0`）
 * - `sampleRate`：采样率（Hz）
 *
 * # 返回值
 * - `Uint8Array`：完整的 WAV 文件字节流
 */
export function encodePcm16WavBytes(
  samples: Float32Array,
  sampleRate = RECOGNIZE_TARGET_SAMPLE_RATE,
): Uint8Array {
  const dataLength = samples.length * 2
  const buffer = new ArrayBuffer(44 + dataLength)
  const view = new DataView(buffer)

  const writeAscii = (offset: number, text: string) => {
    for (let i = 0; i < text.length; i++) {
      view.setUint8(offset + i, text.charCodeAt(i))
    }
  }

  writeAscii(0, 'RIFF')
  view.setUint32(4, 36 + dataLength, true)
  writeAscii(8, 'WAVE')
  writeAscii(12, 'fmt ')
  view.setUint32(16, 16, true) // PCM fmt chunk size
  view.setUint16(20, 1, true) // AudioFormat = 1 (PCM)
  view.setUint16(22, 1, true) // NumChannels = 1 (Mono)
  view.setUint32(24, sampleRate, true)
  view.setUint32(28, sampleRate * 2, true) // ByteRate = sampleRate * channels * 2
  view.setUint16(32, 2, true) // BlockAlign = channels * 2
  view.setUint16(34, 16, true) // BitsPerSample = 16
  writeAscii(36, 'data')
  view.setUint32(40, dataLength, true)

  let offset = 44
  for (let i = 0; i < samples.length; i++) {
    const clamped = Math.max(-1, Math.min(1, samples[i] ?? 0))
    const int16 =
      clamped < 0 ? Math.round(clamped * 32768) : Math.round(clamped * 32767)
    view.setInt16(offset, int16, true)
    offset += 2
  }

  return new Uint8Array(buffer)
}
