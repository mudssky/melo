# 原生音频引擎真实 FFT 频谱与前端统一频谱源适配

## Goal

在共享音频引擎 `crates/melo-audio-engine` 引入无锁 `realfft` 频域抽头，通过 Tauri `Channel` 按页面可见性与播放状态动态推送真实频谱帧，并在前端抽象统一 `SpectrumSource` 无缝适配桌面原生引擎、浏览器 Web Audio 与远端遥控模式，做到零后台 CPU 空转且不破坏既有 Web 端体验与 OpenAPI 契约。

---

## 一、架构总览与数据流

```text
cpal 实时音频回调 (零锁 / 零分配 / 未订阅仅 1 次 Relaxed 原子读)
  └──► SpectrumTapProducer (单声道下混 + 左右 RMS/Peak 原子更新)
         └──► ringbuf::HeapRb<f32> (16,384 样本无锁 SPSC 环形缓冲)
                └──► RealFftSpectrumAnalyzer (按需调用: 去直流 + 1024 点 Hann 窗 + realfft + 32Hz..=16kHz 64 段对数映射 + 快升慢降弹道阻尼)
                       └──► NativePlayerState 频谱推送线程 (~50fps, 暂停/无订阅时 Condvar 零 CPU 休眠)
                              └──► Tauri Channel<DesktopSpectrumFrame> (desktop_subscribe_spectrum / desktop_set_spectrum_active)
                                     └──► 前端统一 SpectrumSource (audioAnalyser.ts)
                                            ├── 'tauri-native'  (outputTarget === 'desktop-native' && 可视化挂载 && visibilityState === 'visible')
                                            ├── 'web-audio'     (outputTarget === 'browser'，沿用既有 AnalyserNode 链路)
                                            └── 'fallback'      (outputTarget === 'remote-daemon' 或非桌面环境回退)
                                                   └──► AudioSpectrumCanvas (ImmersivePlayer 4 款 Canvas 频谱)
```

---

## 二、共享音频引擎 FFT 管线设计（`crates/melo-audio-engine`）

1. **向后兼容约束**：
   - `AudioLevelSnapshot` 字段与 `utoipa::ToSchema` 保持完全不变，确保服务端 OpenAPI 文档零漂移。
   - 保留 `open_cpal_output` 原有签名，新增 `open_cpal_output_with_tap` 供 `AudioEngine::start_session` 注入无锁抽头。
2. **无锁实时 PCM 抽头（`SpectrumTapProducer` + `AudioLevelMeter`）**：
   - 容量 `SPECTRUM_TAP_CAPACITY = 16_384`（48kHz 下约 340ms 余量），在 `AudioEngine::start_session` 打开流前一次性预分配。
   - `cpal` 实时回调每帧仅检查 `tap_active: AtomicBool`（`Relaxed`）：未订阅时直接走原始零开销分支；激活时将播放帧无分配下混为单声道 `try_push` 写入 `HeapProd<f32>`，并原子更新实时左右 RMS 与峰值。
   - 暂停、Seek 冲刷或会话停止时立即清零抽头电平并解绑消费端。
3. **按需真实 FFT 分析器（`RealFftSpectrumAnalyzer`）**：
   - 依赖 `realfft = "3.5.1"`，默认 1024 点（可配置为任意 `>= 64` 的 2 的幂次）Hann 窗 + 帧内去直流偏置（防低频泄漏）。
   - 将有效频谱 bin（`32Hz..=min(16kHz, 0.98 * Nyquist)`）按对数听觉刻度映射为 64 段归一化柱高（`0.0..=1.0`，噪声底 `-60 dBFS`，满度 `0 dBFS`）；低频单 bin 区间采用中心频点线性插值避免阶梯断层，宽 bin 区间融合峰值（0.72）与均值（0.28）。
   - 输出 `SpectrumFrame`：`bars: Vec<f32>`、`rms_left: f32`、`rms_right: f32`、`peak_db: f32`（在线性幅度域平滑后转 dBFS，范围 `-96.0..=0.0`）、`bass_energy: f32`（32Hz..=200Hz 低频综合能量）。
   - 全部输入样本经 `is_finite` 清洗与 `[-1.0, 1.0]` 夹紧，输出严格约束在 `[0.0, 1.0]` 与 `[-96.0, 0.0]`。

---

## 三、可见性门控 Tauri `Channel` 频谱流（`src-tauri`）

1. **强类型 DTO（`DesktopSpectrumFrame`）**：
   - `bars: Vec<f32>`（64 段 `[0.0, 1.0]`）、`rms_left: f32`、`rms_right: f32`、`peak_db: f32`、`bass_energy: f32`、`is_playing: bool`。
   - 全部字段兼容 `tauri-specta`，零 BigInt 兼容问题，自动导出至 `apps/web/src/desktop/bindings.ts`。
2. **IPC 命令**：
   - `desktop_subscribe_spectrum(channel: tauri::ipc::Channel<DesktopSpectrumFrame>, state: State<NativePlayerState>)`：注册新频谱订阅（递增 `generation` 自动淘汰旧推送线程），在独立线程以 ~50fps（20ms）按需执行 FFT 并通过 `Channel` 推送。
   - `desktop_set_spectrum_active(active: bool, state: State<NativePlayerState>)`：`active = false` 时立即递增代次、关闭 PCM 抽头并唤醒退出推送线程。
3. **零后台 CPU 保证**：
   - 播放暂停/停止或无活跃会话时，推送线程关闭 PCM 抽头、发送单帧 `is_playing: false` 静音帧后在 `Condvar` 上完全阻塞休眠（0% CPU，无定时器唤醒），仅在播放恢复/停止/取消订阅/退出时即时唤醒。
   - 前端关闭/重载导致 `channel.send` 失败，或应用触发 `shutdown()` 时，自动退出循环并关闭 PCM 抽头。

---

## 四、前端统一 `SpectrumSource` 抽象（`apps/web`）

1. **三种来源模式（`SpectrumSourceKind`）**：
   - `'tauri-native'`：仅当 `outputTarget === 'desktop-native'` 且位于 Tauri 桌面环境、至少有 1 个可视化组件挂载且 `document.visibilityState === 'visible'` 时，经 `desktop_subscribe_spectrum` 建立 `Channel` 订阅；隐藏、卸载或切换通道时立即退订并调用 `desktop_set_spectrum_active(false)`。绝不在此模式下创建 Web Audio `AudioContext`。
   - `'web-audio'`：`outputTarget === 'browser'` 时沿用既有 `AnalyserNode` + `mapLogFrequencyBands` + AGC 归一化链路，完整保留 Web 端体验。
   - `'fallback'`：`outputTarget === 'remote-daemon'`（或非桌面环境下的兜底）提供平滑多峰律动占位并在暂停时平滑落底，不触碰 Tauri `Channel` 或 Web Audio。
2. **消费者接入与向后兼容**：
   - `AudioSpectrumCanvas` 通过 `acquireSpectrumSource(outputTarget)` 按生命周期自动引用计数管理订阅，并支持任意柱数（如 96 柱）对原生 64 段频谱的平滑插值与快升慢降阻尼。
   - 保留 `registerAudioElementForSpectrum`、`getLivePlaybackSeconds`、`mapLogFrequencyBands`、`notifyHeavyScrollActivity`、`isHeavyScrollActive`、`sampleNormalizedSpectrum` 等全部既有导出，确保歌词时钟与现有测试零破坏。

---

## 五、验收清单（Acceptance Checklist）

- [x] `crates/melo-audio-engine` 引入 `realfft = "3.5.1"`，实现无锁 SPSC PCM 抽头与按需 `RealFftSpectrumAnalyzer`，保持 `AudioLevelSnapshot` 向后兼容
- [x] Rust 单元测试覆盖 440Hz vs 4kHz 对数频段定位、低频能量、静音零值、NaN/Inf 安全夹紧与抽头门控
- [x] `src-tauri` 暴露 `DesktopSpectrumFrame`、`desktop_subscribe_spectrum` 与 `desktop_set_spectrum_active`，暂停/停止/无订阅零后台 CPU，`tauri-specta` 绑定无警告导出
- [x] 前端 `audioAnalyser.ts` 提供统一 `SpectrumSource`（`'tauri-native'` / `'web-audio'` / `'fallback'`），接入 `AudioSpectrumCanvas` 并具备 `visibilitychange`、模式切换与卸载清理门控
- [x] Vitest 单测覆盖 `SpectrumSource` 模式切换、`document.visibilityState` 暂停/恢复门控与卸载清理
- [x] 全部 10 项验证命令通过（fmt / clippy / test（root & src-tauri）/ web test / typecheck / lint:ts / check-openapi）
