# 音频播放引擎与队列状态机重构

## Goal

落地纯 Rust 高音质播放管线（`symphonia 0.6 + cpal 0.18 + rubato 5.2`）替代过渡期 `rodio`，重构 `PlayerBackend` 抽象、队列与会话状态机，支持共享模式高质量重采样与独占/Bit-Perfect 本地直出、Gapless 无缝切歌及可选实时电平/频谱采样输出，与 UI 层彻底解耦。

## Key Decisions

- **默认共享 + 一键独占**：默认共享模式（采样率不一致时在解码线程走 `rubato` 高精度重采样，一致时零拷贝透传）；设置中支持一键切换**独占 / Bit-Perfect 模式**（按曲目切换硬件采样率直出，Windows WASAPI Exclusive / macOS CoreAudio Hog / Linux ALSA `hw:`，旁路软件混音与软件音量衰减）。
- **透明 PCM 管线**：独立解码线程 → 无锁环形缓冲区 → `cpal` 实时声卡回调（回调内零 I/O、零重锁、零堆分配）。
- **无缝播放（Gapless）首版落地**：解码线程支持预打开并无缝衔接下一首同/异采样率曲目，避免专辑连轨爆音或停顿。
- **实时电平/频谱预留**：PCM 管线通过非阻塞旁路抽头（tap）预留轻量电平/频谱快照通道，供桌面端与 Web 播放页动效按需订阅，零侵入核心播放路径。

## Checklist

- [ ] 设计并实现基于 `symphonia 0.6 + cpal 0.18 + rubato 5.2` 的纯 Rust `AudioEngineBackend`（解码线程 + 无锁环形缓冲 + 实时声卡回调）
- [ ] 实现共享模式高精度重采样与独占/Bit-Perfect 模式切换，支持采样率跟随与输出设备切换
- [ ] 首版落地 Gapless 无缝切歌，并在 PCM 管线预留非阻塞电平/频谱快照旁路通道
- [ ] 移除过渡期 `rodio` 依赖与 `rodio_backend.rs`，清理 `player/` 中的 `.lock().unwrap()` 毒锁风险与重复错误包装样板
- [ ] 重构队列与会话状态机，补齐精确 Seek 与真实曲库格式（FLAC/M4A/MP3/OGG）回归测试
- [ ] `pnpm qa` 全部通过
