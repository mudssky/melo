# 桌面端专属交互与系统集成专项巡检（T5）

## Goal

系统巡检并补齐 Melo Tauri v2 桌面端独有的 5 项高价值交互与系统集成场景：远端模式拖放上传至服务端曲库、Rust 原生引擎直驱 OS 媒体控制中心、休眠唤醒与音频设备热插拔自动恢复、迷你胶囊窗与原生引擎/独立桌面歌词窗对齐，以及窗口全屏/还原生命周期细节。

---

## 一、五项巡检与实施方案

### 1. 远端模式拖放文件/目录直传服务端曲库

- **现状问题**：桌面端 `subscribeDesktopFilesDropped` 目前对所有模式统一调用 `/api/open`，在远端模式下服务端无法访问客户端本机文件路径。
- **服务端契约（`src/api/library/upload.rs` + `src/daemon/server.rs` + `src/api/docs.rs`）**：
  - 新增 `POST /api/library/upload?filename=<name>`，采用与 `POST /api/fonts` 一致的原始二进制流请求体模式，通过 `DefaultBodyLimit::max(256 MiB)` 放宽体积上限，复用 `/api/*` Bearer 鉴权中间件。
  - 严格校验音频扩展名白名单：`flac`、`mp3`、`m4a`、`aac`、`ogg`、`opus`、`wav`、`aiff`、`aif`、`alac`、`wma`、`ape`、`wv`。
  - 防路径穿越校验：拒绝包含 `/`, `\`, `..`, `\0`、控制字符、非法字符或空主干的 `filename`。
  - 目标目录：优先选择首个 `enabled && !read_only` 的已配置曲库根目录；若无可用可写根目录，则回退至 `ensure_default_download_root`（`{data_dir}/downloads` 并自动登记曲库根）。
  - 冲突与幂等处理：若同名文件已存在且字节数与 SHA-256 一致，直接复用并返回 `already_existed: true`；若内容不同则自动生成 `name (2).ext` 避免覆盖。
  - 原子落盘后立即调用 `LibraryService::ensure_song_id_for_path` 索引入库并广播 `LibraryEvent::SongUpdated`，返回 `{ song_id, path, filename, size_bytes, already_existed }`。
  - 注册至 OpenAPI（`src/api/docs.rs`）并刷新 `docs/openapi/melo.openapi.json` 与前端 `schema.d.ts`。
- **桌面端与前端（`src-tauri/src/remote_upload.rs` + `commands.rs` + `bridge.ts` + `DesktopRuntimeBridge.tsx`）**：
  - 新增 `desktop_upload_files_to_remote(paths, base_url, token) -> Result<RemoteUploadSummary, String>`：递归展开拖放目录（跳过隐藏文件与非支持音频格式，防符号链接死循环），流式上传至 `{base_url}/api/library/upload?filename=...`（携带 Bearer Token 与 `Content-Length`），返回 `{ uploaded_count, skipped_count, failed_count, uploaded_song_ids, errors }`。
  - `DesktopRuntimeBridge.tsx` 在 `connectionMode === 'remote'` 时：若处于离线模式提示「当前处于离线模式，恢复联网后可拖放上传到远端曲库」；在线时调用 `uploadDesktopFilesToRemote`，展示进度与结果 Toast 并刷新 `['songs']` / `['library']` / `['library-songs']` / `['library-stats']` 等曲库查询。
  - `connectionMode === 'local'` 保持原有 `/api/open` 流程不变。

### 2. OS 媒体控制中心（`souvlaki`）由 Rust `NativePlayerState` 直驱

- **现状问题**：此前 OS 媒体控制依赖前端 React 定时调用 `desktop_update_media_metadata`；在主 WebView 被销毁（T6）后无法继续更新，且 `NativePlayerState::sync_os_media_controls` 此前缺失 `cover_url`、停止态未置为 `Stopped`、播放中缺少周期进度同步。
- **落地方案（`src-tauri/src/native_player.rs` + `apps/web/src/features/player/AudioPlaybackBridge.tsx`）**：
  - 抽离纯函数 `build_native_media_metadata_payload`，完整填充 `title`、`artist`、`album`、`cover_url`（优先取 `track.artwork_url`，缺失时自动从 `stream_url` 推算 `/api/library/songs/{id}/artwork`）、`is_playing`、`position_seconds`、`duration_seconds`；停止态传 `title: None` 映射至 `MediaPlayback::Stopped`。
  - 在起播、加载完成（拿到精确时长）、自动切歌、暂停、恢复、Seek、停止、队列变更及后台 ~5 秒节流刻度均由 Rust 直接更新 `OsMediaControlsState`。
  - `AudioPlaybackBridge.tsx` 在本地与远端模式下均填充 `artwork_url`；保留 `desktop_update_media_metadata` 命令供 `browser` / `remote-daemon` 模式及 WebView 存活时的封面元数据补充使用。

### 3. 休眠唤醒与音频输出设备热插拔自动恢复

- **现状问题**：系统休眠唤醒、拔出耳机或蓝牙断连导致底层 `cpal` 输出流失效时，此前直接报 `audio_backend_aborted` 并停止播放，无自动重连或默认设备回退机制。
- **落地方案（`crates/melo-audio-engine/src/{output.rs,lib.rs}` + `src-tauri/src/native_player.rs`）**：
  - 在 `AudioCallbackState` 与 `AudioEngineSession` 暴露无锁原子查询 `has_output_fault() -> bool`（以及 `mark_output_fault()` 辅助方法），反映 `cpal` 错误回调记录的流失效标志。
  - 在 `src-tauri/src/native_player.rs` 新增纯决策函数 `resolve_device_recovery_plan(attempt, configured_device, available_devices) -> DeviceRecoveryPlan`，执行有界恢复策略（最多 2 次重试，退避 `300ms -> 800ms`）：若已配置设备消失则自动回退系统默认设备（`None`）。
  - 在后台监视循环 `tick_progress()` 与会话中止回调 `on_session_stopped(BackendAborted)` 双入口统一汇聚至无竞态恢复协调器 `trigger_output_fault_recovery`，从最近 `position_seconds` 重新打开并恢复播放；若全部重试失败（如主机无任何输出设备），干净暂停并在 `DesktopPlaybackStateEvent.error` 上报可读错误提示。

### 4. 迷你胶囊窗（`MiniPlayer`）与原生引擎 / 独立歌词窗对齐

- **现状问题**：`MiniPlayer.tsx` 手动调用旧版桌面歌词存储逻辑，未复用 T4 统一的 `useLyricsOverlayControl()`，且缺少便捷交互式进度条拖拽。
- **落地方案（`apps/web/src/features/player/MiniPlayer.tsx` + `MiniPlayer.test.tsx`）**：
  - 歌词按钮与穿透锁定按钮全面接入 `useLyricsOverlayControl()`，与主底栏、沉浸页保持单一真源。
  - 补齐交互式细进度条（支持点击/键盘定位 `seekTo`），与 `desktop-native` 引擎协同支持播停、上/下一首、进度条、原地播放列表抽屉、一键还原主窗。
  - 更新 `MiniPlayer.test.tsx` 覆盖独立歌词窗控制与 `desktop-native` 播控交互。

### 5. 窗口全屏退出与还原聚焦细节巡检

- **现状问题**：主窗口处于原生全屏态直接切换迷你模式时，可能导致 macOS/Windows 将迷你胶囊留在全屏 Space 或覆盖正常窗口尺寸记录。
- **落地方案（`src-tauri/src/window_mode.rs`）**：
  - `enter_mini_mode` 在调整尺寸前先检测 `window.is_fullscreen().unwrap_or(false)`，若为全屏先执行 `window.set_fullscreen(false)`，且全屏态不覆盖 `main_bounds` 持久化尺寸。
  - 还原主窗口（`exit_mini_mode` / `apply_startup_window_policy`）确保执行 `unminimize()`、`show()`、`set_focus()`。
  - 全仓排查确认无过时的设备刻板印象文案。

---

## 二、验收清单（Acceptance Checklist）

- [x] 1. 服务端 `POST /api/library/upload?filename=...` 落地并通过扩展名/路径穿越校验与即时入库单测；OpenAPI 与 TS Schema 零漂移（`node ./scripts/api-docs/check-openapi.cjs` 通过）
- [x] 2. Tauri `desktop_upload_files_to_remote` 与前端 `DesktopRuntimeBridge` 远端拖放流式上传、离线提示、曲库刷新及本地模式 `/api/open` 保底均落地并通过单测
- [x] 3. Rust `NativePlayerState` 在起播/自动切歌/暂停/恢复/Seek/停止与播放刻度中直接驱动 `OsMediaControlsState`（含封面 URL 与停止态），`desktop_update_media_metadata` 保持可用
- [x] 4. `melo-audio-engine` 暴露 `has_output_fault()`，`NativePlayerState` 实现 `300ms -> 800ms` 最多 2 次热插拔/休眠恢复与默认设备回退，失败时干净暂停并上报清晰错误，`resolve_device_recovery_plan` 单测通过
- [x] 5. `MiniPlayer` 接入 `useLyricsOverlayControl()` 并完善进度条与 `desktop-native` 协同；`window_mode::enter_mini_mode` 正确先退出原生全屏并安全还原聚焦；全套验证门禁（fmt / clippy / test / typecheck / lint / openapi）全绿
