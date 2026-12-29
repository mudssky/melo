# 服务端按需音频转码与多端码率/省流策略

## Goal

针对自托管 Web 远程听歌带宽与起播速度痛点（单首 30–50 MB 无损 FLAC vs 3–6 MB 有损音频存在 6–10 倍体积差），在不破坏 Melo 纯 Rust 零外部动态库默认构建与 MIT 许可证纯净度的前提下，落地可选 `ffmpeg` 按需音频转码、单曲去重 LRU 磁盘缓存与多端码率档位策略。

## Confirmed Decisions

- **1A（转码后端与优雅降级）**：可选外部 `ffmpeg` 子进程（支持 `stream.ffmpeg_path` 覆盖或自动探测 `PATH`）；检测到 `ffmpeg` 时启用按需转码与冷门格式兜底（APE/DSF/TAK 等），未检测到时自动降级为原文件直出并在系统状态与前端设置中给出明确提示，保持纯 Rust 主二进制零外部动态库依赖。
- **2A（全端统一编码格式与智能直通）**：统一转码为全浏览器（含 iOS Safari / Android / 桌面端 / 车载）100% 原生兼容的 **AAC in M4A（`-movflags +faststart`）**，提供 4 档策略（`?quality=`）：
  - `saver`：128 kbps AAC（~3.5 MB/首，弱网极限省流）
  - `balanced`（**Web 端默认**）：192 kbps AAC（~5.5 MB/首，音质与起播速度平衡）
  - `high`：320 kbps AAC（~9 MB/首，高码率有损）
  - `original`（**桌面端默认**）：原文件无损直出
  - **智能直通**：若源文件已是浏览器原生支持的有损格式（MP3 / M4A-AAC / OGG）且源码率 ≤ 目标档位，直接透传原文件，绝不做二次有损劣化。
- **3A（去重转码落盘 + LRU 磁盘缓存）**：缓存目录收口至 `<MELO_DATA_DIR>/cache/transcode/`，缓存键为 `(song_id, file_mtime, file_size, profile)`；同键并发请求合并（singleflight）+ 全局并发信号量限流（默认 2 路 ffmpeg）+ 临时文件原子替换落盘；落盘后复走标准字节 Range 静态流响应（毫秒起播 + 完美支持 iOS Safari 拖动）+ 强 `ETag`；后台按 `stream.transcode_cache_max_bytes`（默认 2 GiB）自动 LRU 淘汰。
- **4（多端默认与切换体验）**：Web 端默认 `balanced`，在底栏/设置页提供一键切档（持久化至 `localStorage`）；未来桌面端连远端服务端复用同一 `?quality=` 契约，默认 `original`（无损 FLAC 缓存）并允许手动切换有损档位省磁盘。

## Checklist

- [ ] 扩展配置 `StreamSettings`（`ffmpeg_path`、`transcode_enabled`、`transcode_cache_dir`、`transcode_cache_max_bytes`、`transcode_max_concurrency`）与探测能力
- [ ] 实现转码缓存与调度引擎（`src/domain/library/transcode.rs`）：singleflight 去重、并发信号量、`ffmpeg` 子进程超时/清理、原子落盘、LRU 清理与智能直通判断
- [ ] 扩展 `GET/HEAD /api/library/songs/{id}/stream?quality=original|high|balanced|saver` 与 `/api/system/config`（暴露 `transcode_available` 能力标记）
- [ ] 刷新 OpenAPI 与 `@melo/web` 类型；Web 端默认 `balanced`，增加音质档位切换器与无 `ffmpeg` 时的原音质降级提示
- [ ] 单元测试（直通判断、缓存键失效、LRU 淘汰、无 ffmpeg 降级）+ 真实只读 FLAC 样本转码 Range/304 实测 + `pnpm qa` 全绿
