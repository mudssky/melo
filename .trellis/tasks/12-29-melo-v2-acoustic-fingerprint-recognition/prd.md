# 声学指纹、听歌识曲与跨格式查重（Chromaprint/AcoustID）

## Goal

远期规划：读取音频标准标签中已有的 `ACOUSTID_FINGERPRINT` / `ACOUSTID_ID`，按需计算 Chromaprint 声学指纹用于跨格式查重（如识别同一首歌同时存有 FLAC 与 MP3）与无标签音频识别，并在桌面端/移动端支持麦克风/系统音频听歌识曲。

## Discussion Notes (2026-12-29)

1. **与 `audio_hash` 的职责区分**：
   - `audio_hash`（已落地）：免解码音频体内容哈希，用于 200ms 级曲库搬家/改名/改标签防丢数据与无损歌单往返；
   - 声学指纹（本任务）：解码后基于频谱特征生成的抗压缩、抗噪声指纹（如 Chromaprint），用于听歌识曲与跨格式查重。
2. **文件空间代价与存储边界**：
   - `ACOUSTID_ID` 约 36 B，`ACOUSTID_FINGERPRINT` 压缩字符串约 1.5–3 KB/首，对空间几乎零压力；
   - **默认只读保护**：扫描时免费读取音频里已有的 `ACOUSTID_*` 标签存入 SQLite；新计算的声学指纹默认落库，绝不在自动扫描阶段改写原文件（避免破坏 `read_only` 保护及触发同步盘整首重传）；仅在非只读模式且用户显式确认写回标签时才原子写入音频文件。

## Checklist

- [ ] 确认声学指纹计算实现方式（纯 Rust / FFI Chromaprint / 可选插件）与 AcoustID API 接入策略
- [ ] 扫描器只读提取已有 `ACOUSTID_FINGERPRINT` / `ACOUSTID_ID` 标签入库
- [ ] 按需后台任务计算声学指纹与跨格式查重 UI
- [ ] 听歌识曲（片段采集 / 上传识别）与可选显式标签写回
