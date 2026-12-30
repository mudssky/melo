# 本地曲库离线声学识曲与歌词增强检索

## Goal

基于 Phase 1（`12-29-melo-v2-acoustic-fingerprint-recognition`）已落地的声学指纹基础设施，以及现有 SQLite FTS5 `trigram` 检索底座，聚焦**纯本地、零费用、零外网依赖**的曲库内找歌体验，补齐两条高价值离线检索能力：

1. **纯 Rust Landmark 星座图离线听歌识曲（曲库内原曲识别）**：
   - 在现有 Chromaprint（面向整首文件查重）之外，补充一套面向短片段与抗噪场景的纯 Rust **Shazam 星座图（Constellation Map / Landmark Hashing）**本地索引（复用 `symphonia` 解码 + `rustfft` STFT 时频峰值配对）；
   - **音频片段上传识曲**：支持在 Web/桌面端上传任意位置的 5~15 秒音频片段（MP3/M4A/WAV/WebM 等），在本地曲库中毫秒级定位命中曲目及对应**播放时间偏移（秒）**，支持一键跳转该时间点播放；
   - **实时听歌识曲（麦克风 / 系统音频）**：
     - Web 端支持浏览器麦克风短录（8~15 秒）识别曲库内原曲；
     - Tauri 桌面端支持调用系统音频环回（Loopback）或麦克风采集实时计算星座图指纹，识别当前播放或外放的原曲并定位至本地曲库。
2. **曲库内歌词与多条件检索体验增强**：
   - 完善歌词纯文本清洗索引（剥离 LRC 时间轴标签与元信息头，同步覆盖内嵌、sidecar `.lrc` 与 Overlay 覆盖层歌词，避免时间戳截断中文子串）；
   - 支持显式歌词字段检索（如 `lyrics:关键词` 语法及搜索面板「仅搜歌词」快捷筛选），并与现有 `SmartQuery` 多条件（艺人、专辑、年代、BPM、语种、标签等）自由组合；
   - 搜索结果支持展示**命中歌词句段高亮与时间戳**，点击可直接定位并跳转至该句歌词附近播放。

## 排除项与边界（Non-Goals）

- **不接入付费或外网全网听歌识曲 API**（如 ACRCloud / AudD / 非官方逆向接口），本任务严格保持纯本地离线可用；
- **不包含人声哼唱识别（Query by Humming, QBH）与跨编曲翻唱识别**：星座图算法仅针对同母带/同录音原曲有效；哼唱识别需主旋律音高提取 + DTW，作为远期独立课题另行评估；
- **不包含在线元数据/歌词刮削与 AcoustID 在线补全**：原任务中涉及外部平台（含国内平台 QQ/网易云/汽水及 AcoustID/MusicBrainz）的元数据与歌词补全能力，统一移交至 `12-30-melo-v2-plugin-sources-and-metadata-workbench`，通过 QuickJS 插件生态统一承载；
- 严守默认只读保护边界，本任务不改动用户曲库原始音频文件。

## 前置底座与关键技术取舍

- **为何不直接用 Phase 1 的 Chromaprint 做短片段/实时听歌识曲**：
  - 现有 `src/domain/library/fingerprint.rs` 的 Chromaprint 仅截取前 120 秒、倒排桶仅索引前 ~33 秒且偏移窗口 ±5 秒，设计目标是**整首文件级跨格式查重**；
  - 对于歌曲中后段（副歌）的 5~15 秒短片段，或经过扬声器外放 + 麦克风采集引入的环境噪声与混响，Chromaprint 召回率不足；因此引入 Landmark 星座图索引与 Chromaprint 并存，各司其职。
- **已有检索底座**：
  - `songs_fts` 已启用 SQLite FTS5 `trigram` 分词并索引 `title`、`lyrics`、`genre`；
  - `src/domain/library/query.rs` 的 `SmartQuery` 已支持丰富的多条件结构化检索。

## 待定设计点（开工前讨论）

1. **Landmark 星座图索引存储与增量维护**：采用 SQLite 分桶紧凑 BLOB 表还是独立只读倒排索引文件 + 启动/按需加载，控制几千首曲库下的磁盘占用、内存峰值与后台增量构建耗时。
2. **桌面端系统音频采集方案**：Linux（PipeWire/PulseAudio monitor）、macOS（ScreenCaptureKit）、Windows（WASAPI Loopback）分平台能力边界、权限引导与降级到麦克风采集的策略。
3. **歌词清洗文本同步策略**：确认 `songs.lyrics` / `songs_fts` 在内嵌歌词、sidecar `.lrc`、Overlay 覆盖层更新后的统一回写与重建触发点，避免检索结果与播放页歌词不一致。

## Acceptance Criteria

- [x] 后端落地纯 Rust Landmark 星座图指纹提取、本地倒排索引构建（支持后台增量计算与进度查询）及任意位置短片段匹配 API（返回命中曲目、置信度与时间偏移秒数）
- [x] 支持上传音频片段进行纯本地曲库识曲，并在前端支持一键跳转播放（含按识别时间偏移定位）
- [x] 支持 Web 端麦克风采集与 Tauri 桌面端实时听歌识曲（麦克风 / 系统音频 Loopback）入口
- [x] 完成歌词纯文本清洗入 FTS5 索引（覆盖 Overlay 与 sidecar 歌词），支持显式歌词条件检索（`lyrics:` / 快捷开关）及结果中命中句段高亮与时间戳跳转播放
- [x] 补齐单元测试与集成测试（合成/裁剪测试音频样本验证抗偏移与抗噪命中率，不依赖外网，严禁触碰真实曲库原文件），通过 `pnpm qa`

## 交付与验证记录

- **实施分支与 Worktree**：`feat/offline-recognition-lyrics-search`（`/home/mudssky/.worktrees/melo-offline-recognition-lyrics-search`）
- **核心交付**：
  - 数据库迁移 `migrations/sqlite/20261230000016_landmarks_and_lyrics_plain.sql`：新增纯本地 SQLite 表 `song_landmarks`（`ON DELETE CASCADE`，绝不写回原音频）及 `songs.lyrics_plain` 纯文本清洗列与 FTS5 trigram 触发器（配合 `src/core/db/bootstrap.rs` 幂等回填存量歌词）；
  - 纯 Rust 星座图识曲引擎 `src/domain/library/landmark.rs`（`realfft` 1024 点 STFT、6 对数子带局部极大值、锚点配对 6 字节/条紧凑存储、懒加载内存倒排表与时间差直方图投票）+ 后台构建管理器；
  - 跨平台 `cpal 0.18` 采集与渐进早停会话 `src/domain/library/audio_capture.rs`（Windows WASAPI Loopback / Linux `.monitor` / macOS 降级引导 + 4s/8s/12s 早停）；
  - HTTP API `src/api/library/recognize.rs`（8 条路由）、OpenAPI (`docs/openapi/melo.openapi.json`) 与前端 `schema.d.ts`、CLI `melo library recognize <status|index|cancel|devices|file>`；
  - 歌词增强检索：`SmartQuery` 新增 `lyrics:` / `lrc:`、`LyricsMatchSnippet` 高亮句段与时间戳返回；
  - 前端闭环：`AudioRecognizeModal.tsx`（实时监听 + 上传片段）、`audioWavEncoder.ts`、`recognizeUtils.ts`、`LandmarkIndexCard.tsx`（嵌入曲库维护弹窗）、`LibraryView.tsx`（「搜歌词」芯片 + 「识曲」入口）与 `TrackTable.tsx`（高亮命中歌词行点击按时间戳跳转播放）。
- **验证证据**：
  - `pnpm qa` 全绿（`biome format` / `biome check` 0 错 0 警、`tsc --noEmit`、Vitest 37 文件 130 项通过、`cargo fmt`、`cargo clippy --all-targets -- -D warnings` 0 警、Nextest 559 项单测与集成测试全部通过、`pnpm docs:api:check` OpenAPI 零漂移）；
  - `pnpm web:build` 生产构建通过（`AudioRecognizeModal` 独立分包 7.14 kB gzip）；
  - `pnpm deny:rs` 依赖许可证与安全审计通过。
- **规范**：无需更新 — 本次变更完全沿用现有 `backend` / `frontend` 分层、`tests.rs` 布局、`ApiResponse` 响应壳、SQLite migration 与只读原文件保护边界，所有约束均已由 `pnpm qa` 与现有 spec 覆盖。
