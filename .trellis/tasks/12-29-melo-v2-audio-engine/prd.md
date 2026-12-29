# 音频播放引擎与队列状态机重构

## Goal

落地纯 Rust 高音质播放管线（`symphonia 0.6 + cpal 0.18 + rubato 5.2`）替代过渡期 `rodio`，重构 `PlayerBackend` 抽象、队列与会话状态机，支持本地高解析/独占音频直出（WASAPI Exclusive / CoreAudio Hog / ALSA `hw:`）、无缝切歌与透明 PCM 管线，与 UI 层彻底解耦。

## Checklist

- [ ] 设计并实现基于 `symphonia 0.6 + cpal 0.18 + rubato 5.2` 的纯 Rust `AudioEngineBackend`（解码线程 + 环形缓冲 + 声卡回调）
- [ ] 支持共享模式重采样与独占/Bit-Perfect 输出模式配置，补齐高解析音频采样率跟随与设备切换
- [ ] 移除过渡期 `rodio` 依赖与 `rodio_backend.rs`，清理 `player/` 中毒锁 `.unwrap()` 与样板错误包装
- [ ] 重构队列与会话状态机，补齐无缝切歌、精确 Seek 与真实曲库格式（FLAC/M4A/MP3/OGG）回归测试
- [ ] `pnpm qa` 全部通过
