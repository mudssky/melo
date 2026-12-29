# 音频本地存储、上传封面/歌词与 Blob 存储底座（方案已确认）

## Goal

随 `v2.3` 桌面端初版同期落地统一的本地 `BlobStore` 底座（基于 Apache `opendal` 默认 `services-fs`），在坚守「音频本体留本地曲库目录」的前提下，统一承载歌单自定义封面、只读曲库覆写封面/歌词及后续自定义歌词字体等非音轨真源资产，并通过 `ETag`/`sha256` 与桌面端离线缓存无缝衔接。

---

## 已确认设计决策（2026-12-29 定稿）

### 1. 音频本体 vs 非音轨附属资产边界

- **音频本体**：坚守本地曲库目录直读（不耦合进 OSS；云端 OSS 仅作外部 `rclone` 定时单向容灾备份）。
- **非音轨真源资产（`BlobStore`）**：歌单自定义封面、只读曲库覆写封面/歌词、后续自定义歌词字体（`.woff2`/`.ttf`/`.otf`）等用户产生且不可丢失的资产，统一经由 **`opendal`** 落盘；默认仅启用 `services-fs` 本地文件系统后端，未来按需通过 Cargo feature-gate 可扩展 S3 / OSS / WebDAV。

### 2. 存储布局、统一索引与孤儿清理

- **内容寻址目录**：`data_dir/blobs/<sha256前2位>/<sha256>`，相同内容自动去重，写入走临时文件原子 rename；
- **SQLite 统一元数据表（`blobs`）**：记录 `id`、`sha256`、`mime`、`size_bytes`、`kind`（`artwork_overlay` / `lyrics_overlay` / `playlist_cover` / `custom_font`）、`created_at` 等；
- **孤儿 GC 清理**：`data_dir/blobs/` **严禁 LRU 自动淘汰**；仅在覆盖层写回音频本体、歌单更换/删除封面或删除自定义字体后，对无业务引用的孤儿 Blob 提供定期/手动安全 GC 回收。

### 3. 只读曲库覆写与优先级

- **统一读取优先级**：`Blob 覆盖层 > 旁置 Sidecar > 音频内嵌`（与 `12-29-melo-v2-sidecar-artwork-lyrics` 保持一致）；
- **只读曲库（`read_only = true`）**：允许用户上传覆写封面/歌词先存入本地 `BlobStore` 作为 overlay 立即生效，解除只读后提供「一键批量写回音频本体（并释放对应 overlay）」能力。

### 4. 与桌面端离线缓存的边界与衔接（`data_dir` vs `cache_dir`）

- **物理与生命周期严格分离**：
  - 服务端 `BlobStore` 位于 `data_dir/blobs/`，属于**不可丢的真源数据**（纳入备份、永不 LRU 淘汰）；
  - 桌面端远端离线缓存位于 `cache_dir/profiles/<server_id>/`（见 `12-29-melo-v2-desktop-remote-offline-cache`），属于**可重建的本地副本**（不入备份、受 LRU 容量上限管理）。
- **上游 → 下游透明贯通**：服务端封面/歌词/字体接口按统一优先级返回最新内容并附带稳定 **`ETag`（内容 `sha256`）**，桌面端离线缓存仅比对 `ETag` 即可增量刷新本地副本，无需感知服务端资源究竟来自内嵌、Sidecar 还是 `BlobStore` 覆盖层。
- **统一设置页收纳**：在设置页「存储与缓存」分区中明确分开展示「应用数据（Blob 资产占用与孤儿清理）」与「离线/转码缓存（LRU 上限与清理）」。

### 5. 范围裁剪

- **「缺封面批量在线补齐」不绑入本任务**：保持本任务聚焦 `BlobStore` 底座、歌单自定义封面、只读曲库覆写与一键回写，缺封面批量刮削工具留待后续按需单开。

---

## Checklist

- [x] 确认 `opendal`（`services-fs`）选型、内容寻址与孤儿 GC、只读覆写优先级、与桌面离线缓存 `data_dir`/`cache_dir` 分离衔接及范围裁剪
- [x] 引入 `opendal`（仅启用 `services-fs`），封装 `BlobStore` 服务、配置项与 `blobs` / `song_asset_overlays` 表迁移
- [x] 接入歌单自定义封面与只读曲库覆写封面/歌词读写接口（统一输出 `ETag`/`sha256`）及解除只读后一键回写流程
- [x] 实现孤儿 Blob 统计与安全 GC 清理，在设置页「存储与缓存」分区展示 Blob 资产占用与 LRU 缓存对照
- [x] 补齐单元/集成测试并通过 `pnpm qa` 与 `ser8` 实机部署验收
