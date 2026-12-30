# AcoustID 在线识曲、音频片段识别与实时听歌识曲

## Goal

基于 Phase 1（`12-29-melo-v2-acoustic-fingerprint-recognition`）已落地的纯 Rust `rusty-chromaprint` + `symphonia` 声学指纹底座与 `song_fingerprints` 数据表，补齐在线识别与实时听歌识曲闭环：

1. **AcoustID 在线识别与无标签曲目补全**：复用 `song_fingerprints.fingerprint_text`（AcoustID 兼容压缩 base64）与时长调用 AcoustID Lookup API（含 MusicBrainz 元数据解析），支持在单曲编辑抽屉或批量维护界面为无标签/乱码曲目一键识曲、预览候选结果，并在用户确认后按当前保存策略（SQLite Overlay 覆盖层或非只读模式原子内嵌写回）回填标题、艺人、专辑与发行年份。
2. **音频片段上传识曲**：支持在 Web/桌面端上传一段音频片段（如录制的小段 MP3/M4A/WAV/WebM），服务端或本地计算 Chromaprint 指纹后同时匹配「本地曲库（零外网依赖）」与「AcoustID 在线库」，返回最佳候选并可一键跳转播放曲库中对应曲目。
3. **实时听歌识曲（麦克风 / 系统音频）**：
   - Web 端支持浏览器麦克风短录（8~15 秒）上传识曲；
   - Tauri 桌面端支持调用系统音频环回（Loopback）或麦克风采集实时计算声学指纹，实现类似 Shazam 的「听歌识曲」体验。
4. **可选显式 `ACOUSTID_*` 标签写回**：仅在非只读模式（`read_only = false`）且用户显式确认时，支持将识别出的 `ACOUSTID_ID` 与 `ACOUSTID_FINGERPRINT` 原子写回音频文件标签，严守默认只读保护边界。

## 前置底座（Phase 1 已就绪）

- 数据库表 `song_fingerprints` 已预留 `acoustid_id`、`fingerprint_text`（URL-safe base64 压缩指纹）、`fingerprint_raw`、`fingerprint_duration`、`algorithm_version` 与 `source` 字段；
- 纯 Rust `compute_chromaprint_from_path`、`compress_chromaprint_base64` / `decompress_chromaprint_base64` 与倒排桶相似度匹配已封装在 `src/domain/library/fingerprint.rs`；
- 扫描器已支持免费只读提取音频内已有的 `ACOUSTID_ID` / `ACOUSTID_FINGERPRINT` 标签；
- 歌曲编辑保存策略（Overlay / Embedded）与原子写回机制已就绪。

## 待定设计点（开工前讨论）

1. **AcoustID API Key 配置方式**：支持用户在设置页/配置文件填写自有 AcoustID Client Key（带速率限制与本地缓存，严禁明文入 Git）。
2. **本地曲库优先 vs 在线识别顺序**：音频片段/实时识曲是否默认先查本地曲库指纹（零延迟、免 Key），未命中或用户勾选时再查 AcoustID 在线库。
3. **桌面端系统音频采集方案**：Linux（PipeWire/PulseAudio monitor）、macOS（ScreenCaptureKit）、Windows（WASAPI Loopback）分平台能力边界与降级策略。

## Acceptance Criteria

- [ ] 后端支持配置 AcoustID Client Key（脱敏展示、不入 Git）并实现 AcoustID Lookup API 客户端与限流重试
- [ ] 支持对单首曲目或无标签曲目批量发起 AcoustID 在线识曲、候选结果预览，并按保存策略（Overlay / Embedded）安全回填元数据
- [ ] 支持上传音频片段进行「本地曲库 + AcoustID 在线」混合识曲并返回可跳转曲目
- [ ] 支持 Web 端麦克风采集与桌面端实时听歌识曲入口
- [ ] 支持在非只读模式下由用户显式确认后将 `ACOUSTID_ID` / `ACOUSTID_FINGERPRINT` 原子写回音频标签
- [ ] 补齐单元测试与集成测试（使用 Mock HTTP，不依赖外网），通过 `pnpm qa`
