# 原生音频引擎真实 FFT 频谱与前端统一频谱源适配

## Goal

在共享音频引擎引入无锁 realfft 频域抽头，通过 Tauri Channel 按可见性动态推送频谱帧，前端抽象统一 SpectrumSource 适配原生与浏览器播放。
