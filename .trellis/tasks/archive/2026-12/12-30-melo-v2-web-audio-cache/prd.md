# Web 端音频流 HTTP 原生缓存省流优化（版本指纹 + Cache-Control）

## Goal

通过极简的标准 HTTP 缓存头与曲目版本指纹改造，让浏览器（Edge / Chrome 等）原生 HTTP 磁盘缓存对已转码缓存流和原声流真正生效，使 Web 端重复播放、切回上一首与单曲循环能够直接命中 `from disk cache` 省下重复流量，而无需在前端自建复杂的本地音频存储层。

## 架构决策：明确不做 Web 端 IndexedDB / CacheStorage 音频缓存池

经讨论确认，**Web 端不自建 `IndexedDB` 或 `CacheStorage` 持久化音频缓存池**，核心原因如下：

1. **符合业界主流分工**：无论是商业 Web 播放器（Spotify / Apple Music / 网易云 / QQ 音乐网页版）还是主流自托管音乐 Web 端（Navidrome / Jellyfin / Plex / Koel），默认均不在浏览器里自建持久化磁盘音频缓存池，重缓存与离线能力统一由原生客户端承担。
2. **Melo 已有双层可控缓存，避免重复建设**：
   - 服务端已具备按需转码 LRU 缓存池与封面缩略图缓存（设置页可视化管理）；
   - Tauri 桌面端已具备完整的 3 件套明文离线缓存池（音频 / 去重封面 / 歌词，支持 Auto LRU 与 Pinned 永不淘汰）；
   - Web 端明确定位为轻量化、随开随听入口，不需要再维护第三套客户端音频存储引擎。
3. **浏览器环境限制与维护成本高**：
   - 局域网 HTTP 访问场景（如 `http://melo.internal`）不满足浏览器安全上下文要求，`CacheStorage` 与 `ServiceWorker` 直接不可用；
   - 若改用 `IndexedDB` + `Blob URL` 兜底，需要额外处理整曲后台拉取、大文件内存占用、跨版本缓存失效、浏览器配额被动驱逐与前端管理 UI，复杂度高且对大体积 FLAC 不友好。
4. **标准 HTTP 缓存性价比最高**：浏览器原生 HTTP 磁盘缓存本身支持 `206 Partial Content` 音频分片缓存与自动容量淘汰，仅需修正响应头策略和 URL 版本指纹即可达到「重播省流量、改文件不脏缓存」的效果。

## 现状问题定位

在 `src/api/library_stream.rs` 中：

- 首次实时转码流返回 `Cache-Control: private, no-store, no-transform`（合理，避免浏览器缓存不完整流式响应）。
- 但原声流与已命中服务端转码缓存的完整文件当前返回 `Cache-Control: private, max-age=0, no-transform`，且在携带 `Range` 请求头时跳过 `304 Not Modified`；导致 `<audio>` 重播同一曲目时浏览器判定缓存立即过期，每次仍重新拉取服务端流量。

## 设计方案

1. **音频流 URL 附带曲目版本指纹**：
   - 后端曲目列表 / 详情响应已具备或可复用稳定版本标识（如 `mtime` / `updated_at` 或 `audio_hash`）；
   - 前端拼装 `/api/library/songs/{id}/stream` 时附带稳定版本 query（如 `&v=<version>`），文件元数据写回或文件替换后 URL 自动变化，天然防脏缓存。
2. **后端放宽完整流的 `Cache-Control`**：
   - 仅当流式结果已解析为完整静态文件（`original` / `passthrough` / `fallback-original` / `transcoded-cache`）且请求携带版本指纹 `v` 时，返回 `Cache-Control: private, max-age=604800, no-transform`（7 天；仍保留 `ETag` 与 `Accept-Ranges: bytes`）；
   - 未带 `v` 参数的兼容请求保持 `private, max-age=0, no-transform`；
   - 实时转码流（`transcoded-live`）继续严格保持 `private, no-store, no-transform`。
3. **（可选）设置页轻量提示**：
   - 在 `StorageCachePanel` 中补一句轻量说明，明确「当前面板展示服务端存储与转码缓存；Web 端音频复用浏览器原生 HTTP 缓存，本地离线缓存池由桌面端提供」，消除认知歧义。

## 验证与验收清单

- [x] 后端 `src/api/library_stream.rs` 对带 `v` 参数的完整静态/已缓存流返回 `private, max-age=604800, no-transform`，实时转码流仍返回 `private, no-store, no-transform`
- [x] 前端音频流 URL 拼接附带稳定版本参数 `v`，曲目变更后自动刷新 URL
- [x] 补充后端集成测试与前端 URL 构造单元测试，覆盖有/无 `v` 参数与实时流边界
- [x] `pnpm qa` 全部通过（合并 `master` 后 `589ec38`：Biome 0 告警、TS 0 错、Vitest `24 + 76` 全过、Rust `clippy` 0 告警、`nextest` 521 通过、OpenAPI 0 漂移）
- [x] 已快进合入 `master`（`589ec38`）并清理临时 worktree 与功能分支
