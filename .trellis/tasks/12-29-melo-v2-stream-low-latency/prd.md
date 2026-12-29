# Web 端转码流式低延迟起播优化（<1s 出声，方案已定稿）

## Goal

在进入 Tauri v2 桌面端开发（`12-29-melo-v2-tauri-desktop`）之前，解决当前自部署 Web 端按需转码模式下首次播放一首歌需要等待 **5–6 秒以上**才出声的体验瓶颈，将未命中缓存时的首次出声延迟压降至 **< 1 秒（目标 200–400 ms）**，同时保留磁盘 LRU 缓存复用、流畅进度条拖动（Seek）与多端浏览器兼容性。

## Confirmed Decisions (2026-12-29)

1. **流式传输架构（方案 A）**：采用「实时管道流 + 后台 Tee 同步落盘缓存 + 未缓存期间拖动走 `?offset=<秒>`（`ffmpeg -ss`）」；命中缓存直接走标准 HTTP `Range 206`。
2. **流式编码协商**：现代浏览器优先 **`Ogg/Opus` (`libopus`)**（由前端 `audio.canPlayType('audio/ogg; codecs="opus"')` 探测），不支持时自动回退 **`MP3` (`libmp3lame`)**；原文件直出与智能直通保持不变。
3. **叠加体验优化**：顺手接入**下一首低优先级后台预热（Pre-warm）**、客户端断开后及时清理未复用 `ffmpeg` 子进程以及 `Server-Timing` 观测头。

## Root Cause & Real Benchmark on `ser8`

当前 `12-29-melo-v2-stream-transcode` 的实现链路为**阻塞式整曲转码落盘**：
1. 浏览器请求 `/api/library/songs/{id}/stream?quality=balanced`；
2. 服务端调用 `ffmpeg` 将整首歌转码为 `.m4a` 并附带 `-movflags +faststart`（需要把整首歌编码完毕再重写头部 `moov` 原子）；
3. 等 `ffmpeg` 彻底退出、原子 rename 落盘后，Axum 才打开缓存文件向浏览器返回第一个字节。

在 `ser8` 本机针对真实曲库一首 33.28 MB 的 FLAC（只读样本）的实测数据：

| 方案 / 编码器 | 首字节延迟 | 前 64 KB（够浏览器起播） | 整曲总耗时 | 输出体积 |
| --- | --- | --- | --- | --- |
| **现状：整曲 `m4a + faststart` 落盘后返回** | **5,997 ms** | **~6,000 ms** | 5,997 ms | 6.35 MB |
| **流式 `Ogg/Opus` 160k (`libopus`)** | **40 ms** | **56 ms** | **2,124 ms** | **5.75 MB** |
| **流式 `MP3` 192k (`libmp3lame`)** | **29 ms** | **59 ms** | **3,187 ms** | 6.30 MB |
| **流式 `fMP4/AAC` 192k (`empty_moov+frag_keyframe`)** | **37 ms** | **97 ms** | 5,477 ms | 6.42 MB |
| **流式 `ADTS/AAC` 192k (`aac`)** | **33 ms** | **87 ms** | 5,634 ms | 6.39 MB |

结论非常清晰：
- 延迟几乎 100% 来自**「等整首歌转完才吐首字节」**以及 **FFmpeg 内置软件 `aac` 编码慢于 `libopus`/`libmp3lame` 2–3 倍**；
- 只要改为 **stdout 实时流式推送（Tee 边推边落盘）**，浏览器在 **100 ms 内**就能拿到足够开播的音频帧，算上网络 RTT 与解码，实感起播能稳稳压进 **200–400 ms**。

## Architecture Options & Discussion Points

### 1. 流式传输架构选型

- **方案 A（推荐主力）：实时管道流 + 后台 Tee 落盘缓存 + 偏移 Seek（Navidrome / Subsonic 经典模式）**
  - **缓存已命中**：直接走现有磁盘缓存文件 + 标准 HTTP `Range 206`（~30 ms 出声，毫秒级任意拖动）。
  - **缓存未命中（首次播）**：
    1. 服务端直接启动 `ffmpeg ... pipe:1`，一边把流式块实时 `chunked` 推给 HTTP 响应（Traefik 已配 `flushInterval: "-1"`，零缓冲直透），一边在后端同步 Tee 写入临时缓存文件；
    2. 若流完整跑完，后台自动原子 rename 入 LRU 磁盘缓存（甚至可顺手保留完整流，后续再听同一首歌直接走缓存 Range 206）；
    3. 前端继续使用原生 `<audio>`，进度条总时长用歌曲元数据 `duration_ms` 兜底（防止流式响应期间 `el.duration === Infinity`）。
  - **未转完期间拖动进度条（Seek）怎么处理？**
    - 若磁盘缓存已落盘完成：前端可直接对同一 URL 发 Range 请求（或无缝切到缓存 URL）；
    - 若还在转码中途就拖动：前端把 `<audio>.src` 切为 `?quality=balanced&offset=<秒>`，服务端直接起 `ffmpeg -ss <秒> -i <src> ... pipe:1`（同样 ~100 ms 出声；带 `offset` 的临时流不覆盖完整缓存，避免污染）。
  - **优点**：零前端新依赖、原生 `<audio>` 在桌面和移动端后台/锁屏播放最稳定、实现简洁可靠。

- **方案 B：HLS 点播分片（`m3u8` + 2–4 秒 `fMP4` 分片，类似 Jellyfin / Apple Music）**
  - **优点**：对 30 分钟–2 小时超长音频（DJ Mix / 演唱会 / 交响乐）任意 Seek 最省 CPU，只转目标时间点附近分片；
  - **缺点**：前端需引入 `hls.js`，后端要维护分片生命周期、按需切片调度和缓存清理，对 3–5 分钟常规单曲复杂度明显高于方案 A。

### 2. 流式编码格式与封装选型

结合 `ser8` 实测速度、音质与浏览器原生流式兼容度：

| 候选格式 | `ser8` 整曲转码速度 | 首 64 KB 延迟 | 同码率音质 | 浏览器 `<audio>` 兼容性 |
| --- | --- | --- | --- | --- |
| **Ogg/Opus**（`libopus`） | **最快（2.1s）** | **56 ms** | **最佳**（160k ≈ 256k AAC/MP3） | Chrome / Edge / Firefox / Safari 17.4+ / iOS 17.4+ 全支持 |
| **MP3**（`libmp3lame`） | **快（3.2s）** | **59 ms** | 良好（192k/320k 听感极稳） | **100% 全平台全版本通吃**，天然无头帧流式格式 |
| **fMP4/AAC** | 慢（5.5s） | 97 ms | 良好 | 通用，但流式 `empty_moov` 跨浏览器细节略多 |

- **推荐策略**：
  - **选项 1（最省心统一）**：流式默认用 **MP3 (`libmp3lame`)**（首 64KB 59ms、整曲 3.2s、全浏览器零坑），或用 **Ogg/Opus (`libopus`)**（更快更省流音质更好，对不支持 Opus 的老浏览器由前端按 `audio.canPlayType('audio/ogg; codecs="opus"')` 自动回退 MP3）；
  - **选项 2（自适应协商，推荐！）**：前端通过 `canPlayType` 探测，现代浏览器默认请求 `format=opus`（`audio/ogg`，2.1s 跑完 + 最低流量 + 最好音质），不支持的旧 Safari/设备自动请求 `format=mp3`（`audio/mpeg`），服务端同时保留 `m4a` 或统一迁移到可流式格式。

### 3. 叠加体验优化：「下一首后台预热（Pre-warm）」+ 耗时可观测

- **下一首静默预热**：当前曲目播放稳定（如已播放超过 5–10 秒）后，前端静默调一个轻量 `POST /api/library/songs/{next_id}/stream/prewarm?quality=...`（低并发信号量，不抢占当前切歌优先级）；等切下一首时直接命中磁盘缓存，**~30 ms 瞬时出声 + 满血 Range 拖动**。
- **`Server-Timing` 可观测头**：流接口响应头附上 `Server-Timing`（查库 / 缓存命中 / 首包起流耗时），前端与开发排查一眼量化。
- **中断清理防泄漏**：用户快速连点切歌时，客户端断开连接后服务端立即终止未被缓存任务共享的 `ffmpeg` 子进程（或对已有 `0 -> EOF` 缓存流设置合理后台完成上限），防止并发爆 CPU。

## Checklist

- [x] 与用户确认流式架构（方案 A：实时管道流 + Tee 缓存 + `offset` Seek）
- [x] 与用户确认流式编码格式（Opus 优先 + 自动回退 MP3）
- [x] 与用户确认同步接入「下一首后台预热（Pre-warm）」
- [x] 后端重构 `TranscodeService` 与 `/api/library/songs/{id}/stream`：支持实时流式响应 + Tee 后台原子落盘 + `?offset=` Seek + 客户端断连清理 + `Server-Timing`
- [x] 前端 `AudioPlaybackBridge` 适配流式 `duration_ms` 兜底、未缓存期间拖动走 `offset` 重建流、以及下一首低优先级预热
- [x] 使用临时样本验证冷启动首字节 < 200ms、完整出声 < 1s、Seek 与缓存命中切换、客户端中断不残留僵尸 `ffmpeg` 进程，并通过 `pnpm qa`
