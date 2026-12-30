# Design：本地曲库离线声学识曲与歌词增强检索（1A + 2A + 3A）

## 确认方案摘要

- **1A — Landmark 星座图存储**：新建本地 SQLite 表 `song_landmarks`（紧凑 BLOB，`ON DELETE CASCADE`）+ 进程内懒加载倒排表。**严禁写回音频原文件**，纯粹作为随时可重建的本地离线检索索引。
- **2A — 音频采集与渐进早停**：
  - 片段上传 & Web 麦克风：前端通过 Web Audio API 打包 11025 Hz 单声道 WAV（10s ≈ 220 KB）或上传常见音频文件至 `POST /api/library/recognize/audio`；
  - 本机系统音频 Loopback：复用 `melo` daemon 已有的 `cpal 0.18`（Windows WASAPI Loopback、Linux PipeWire/PulseAudio `.monitor`、macOS 降级为输入/虚拟设备选择 + 引导提示）；
  - 渐进式早停：实时监听在 4s / 8s / 12s 自动试探匹配，高置信度命中即提前停止并返回结果。
- **3A — 歌词纯文本清洗索引与命中跳转**：
  - `songs` 表新增 `lyrics_plain TEXT`（保留 `songs.lyrics` 原文），`songs_fts` 改由 `COALESCE(NULLIF(lyrics_plain, ''), lyrics, '')` 驱动；
  - `SmartQuery` 新增 `lyrics:` / `lrc:` 字段语法；
  - 搜索结果新增可选 `lyrics_match`（命中歌词句文本 + `timestamp_seconds` + `matched_term`），前端展示高亮句段，点击直跳该时间点播放。
- **前端入口**：搜索栏右侧「听歌识曲」按钮 → 居中双 Tab 弹窗（实时识曲 / 上传片段）；搜索栏旁增加「搜歌词」快捷切换芯片；曲库维护「声学指纹与查重」弹窗顶部增加 Landmark 索引覆盖率与后台构建控制卡片。

## 关键算法参数（Landmark 星座图）

- 目标采样率：`11025 Hz` 单声道（`symphonia` 解码 + 抗混叠降采样）
- STFT：`FFT_SIZE = 1024`（92.9 ms）、`HOP_SIZE = 512`（46.4 ms，~21.53 帧/秒）、Hann 窗、使用 `realfft`
- 有效频段：`bins 10..420`（~108 Hz ~ 4520 Hz），划为 6 个对数子带，每帧每子带取局部极大值且高于局部时频自适应阈值，抵抗外放频响失真与环境噪声
- 配对哈希：锚点 `(t1, f1)` 与 `dt ∈ [3..=45]` 帧内最多 5 个目标星点配对，编码为 30-bit `u32` hash，紧凑 6 字节/条（`[u32 hash LE, u16 t1_frame LE]`），每首 3~4 分钟曲目约 20~35 KB
- 匹配投票：内存倒排表 + 高频桶剪枝 + `(song_id, offset_bin)` 时间差直方图投票 + 邻域聚合 + 信噪比（peak ratio）综合置信度评分

## 实施批次

- [x] 批次 1：Migration (`song_landmarks` + `songs.lyrics_plain` + FTS5) + 歌词清洗/显式 `lyrics:` 检索与命中句段时间戳提取
- [x] 批次 2：纯 Rust Landmark 星座图引擎、懒加载倒排表、后台索引任务管理器与 `cpal` 本机采集会话
- [x] 批次 3：HTTP API (`src/api/library/recognize.rs`) + OpenAPI 契约刷新 + CLI 命令
- [x] 批次 4：Web 前端（搜歌词模式与命中句段跳转、`AudioRecognizeModal` 实时/上传识曲、曲库维护 Landmark 索引卡片）
- [x] 批次 5：Rust 单测/集成测试 + 前端单测 + `pnpm docs:api` + `pnpm qa` + `pnpm web:build`
