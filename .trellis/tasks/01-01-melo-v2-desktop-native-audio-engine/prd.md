# 抽取共享 melo-audio-engine 并落地桌面端三模式播放架构

## Goal

将纯 Rust 音频引擎从 `src/domain/player/audio_engine/` 解耦抽取为 workspace 共享 crate `crates/melo-audio-engine` 并内嵌至 `src-tauri`，使桌面端无论处于本地模式还是远端模式（停用本地 sidecar）均默认由进程内原生引擎驱动本机声卡，提供无损解码、独占 Bit-Perfect、Progressive 边下边播流式解码与脱离 WebView 的独立队列推进能力，同时落地三模式出声架构（`desktop-native` / `browser` / `remote-daemon`）。

---

## 一、架构边界与共享 Crate 设计

### 1.1 单一事实源边界

- **业务数据不变**：SQLite 曲库、歌单、插件、元数据写回与刮削全部留在当前连接的 Melo HTTP/WS 服务端（本地模式为本机 sidecar，远端模式为远端服务），绝不搬入 `src-tauri`。
- **共享音频引擎 `crates/melo-audio-engine`**：
  - 独立于根仓 `Settings`、`MeloError`、`sqlx`；自带 `AudioEngineError`（`thiserror`）与 `AudioEngineConfig`。
  - 通过可选特性 `utoipa` 为 `AudioEngineStatus`、`AudioStreamSpec`、`AudioOutputDeviceInfo`、`AudioLevelSnapshot` 提供 `ToSchema`，保证根仓 OpenAPI 契约与既有完全一致（零漂移）。
  - 根仓 `src/domain/player/audio_engine/` 保留薄适配/重导出层，实现 `PlaybackBackend` 与 `PlaybackSessionHandle`，确保 `melo` 二进制、`export_openapi` 与全部既有测试无感兼容。

### 1.2 Progressive 流式 `MediaSource`（`ProgressiveFileSource`）

为支持远端 HTTP 音频流（含 FLAC / WAV / MP3 / M4A / OGG）免等整首下载即可秒起播并支持任意 Seek：

- 由 `create_progressive_file_source(total_len)` 创建成对的 `(ProgressiveFileSource, ProgressiveFileWriter)`，共享底层 `NamedTempFile`（独立写/读 `File` 句柄避免共享内核偏移互相干扰）与 `Mutex<ProgressiveState> + Condvar`。
- **边下边播**：后台异步 HTTP 下载任务通过 `reqwest` `bytes_stream` 持续调用 `writer.write_chunk(&bytes)` 并 `notify_all()`；`SymphoniaTrackDecoder` 在首批字节落盘后即可探测帧头并立即开播。
- **任意 Seek**：`ProgressiveFileSource::seek` 支持 `Start` / `Current` / `End`（已知 `Content-Length` 时瞬时定位，否则等待 EOF 确定长度）；读取位置超过当前已写入字节时阻塞等待对应区间就绪，已下载区间内零延迟命中。
- **快速取消与错误传播**：通过 `ProgressiveCancelHandle`（以及 `Drop`）立即设置 `cancelled = true` 并唤醒所有等待线程，切歌或停止时绝不阻塞；网络异常通过 `writer.fail(msg)` 传回解码线程。

---

## 二、桌面端内嵌播放器（`src-tauri/src/native_player.rs`）

### 2.1 脱离 WebView 的独立队列与状态机（为 T6 铺路）

- `NativePlayerState` 持有内嵌 `melo_audio_engine::AudioEngine` 与独立队列状态：
  - `queue: Vec<NativeQueueTrack>`、`current_index: Option<usize>`、`repeat_mode: off | one | list | shuffle`、`volume: u8 (0..=100)`、`muted: bool`、`active_owner: bool`。
- **音源解析优先级**：若 `local_path` 存在且文件可读，直接打开本地文件；否则携带可选 `Authorization: Bearer <token>` 请求 `stream_url`，结合 `Content-Type` 与 `ext_hint` 推断封装格式，通过 `ProgressiveFileSource` 边下边播。
- **Rust 后台自动推进**：独立监听 `EngineRuntimeEvent::PlaybackStopped`；曲目自然播完（`NaturalEof`）后在 Rust 层按 `repeat_mode` 自动切到下一首（或单曲循环/随机/列表末尾停止），并在事件中携带 `finished_track_id` 供前端补记 `naturally_ended` 听歌统计；即使主 WebView 被销毁（T6 内存治理），播放、自动连播与 OS 媒体控制仍持续运转。
- **托盘 / 全局快捷键 / OS 媒体中心直连**：当原生引擎处于活动归属态（`active_owner == true`）时，`dispatch_media_action` 直接在 Rust 层驱动 `NativePlayerState`（并即时推送 `DesktopPlaybackStateEvent` 同步前端）；当用户显式切换至非常规通道（`browser` / `remote-daemon`）释放归属权时，回退为向前端派发 `DesktopMediaActionEvent`。

### 2.2 IPC 命令与事件契约（`tauri-specta`）

> 约定：所有 `i64`/`u64`/`usize` 字段均标注 `#[specta(type = specta_typescript::Number)]`（或 `Option<specta_typescript::Number>`），避免 `BigIntForbidden`。

- **Commands**：
  - `desktop_player_play_queue(tracks, start_index, initial_position_seconds, repeat_mode, volume, muted)`
  - `desktop_player_update_queue(tracks, current_index)`
  - `desktop_player_toggle_play` / `desktop_player_play` / `desktop_player_pause` / `desktop_player_stop(release_owner)`
  - `desktop_player_next` / `desktop_player_previous` / `desktop_player_seek(position_seconds)`
  - `desktop_player_set_volume(volume)` / `desktop_player_set_mute(muted)` / `desktop_player_set_repeat(repeat_mode)`
  - `desktop_player_set_device(device)` / `desktop_player_set_exclusive(enabled)`
  - `desktop_player_status` / `desktop_player_list_devices`
- **Event**：
  - `DesktopPlaybackStateEvent`：播放中约 4Hz（250ms）节流推送进度；切歌、播停、Seek、音量/静音、循环模式、设备/独占切换、自然播完、出错时立即推送。

---

## 三、前端三模式出声与防误触体验

### 3.1 `OutputTarget` 语义与旧配置迁移

- `OutputTarget = 'desktop-native' | 'browser' | 'remote-daemon'`。
- 默认值与旧 `'daemon'` 迁移：
  - Tauri 桌面端：默认 `'desktop-native'`，旧 `'daemon'` 自动迁移为 `'desktop-native'`。
  - Web 浏览器：默认 `'browser'`，旧 `'daemon'` 自动迁移为 `'remote-daemon'`；若误存 `'desktop-native'` 自动回退 `'browser'`。

### 3.2 桌面端防误触交互收敛

- **顶部/底部日常浮窗（`AudioStatusPopover`）**：
  - Tauri 桌面端保持简洁：展示原生引擎实时流规格、当前输出设备、独占直出开关与流媒体音质档位，**不在日常浮窗暴露非常规出声通道按钮**。
  - 仅当用户处于非默认高级通道（`browser` 或 `remote-daemon`）时，顶部展示状态徽章与一键 **「恢复本机原生播放」** 按钮。
  - Web 浏览器保持 `浏览器播放` 与 `远端主机扬声器` 常规双选项。
- **音频设置页（`AudioSettingsView`）**：
  - Tauri 桌面端将 **本机音频输出设备** 与 **独占 / Bit-Perfect 直出模式** 置顶突出展示，并直接驱动 `src-tauri` 原生引擎。
  - 将非常规出声通道切换收纳在默认折叠的 **「高级选项（非常规出声通道）」** 面板内：
    - 本地模式展示 2 项：`本机原生引擎（默认）`、`浏览器音频`；
    - 远端模式展示 3 项：`本机原生引擎（默认）`、`浏览器音频`、`远端主机扬声器（遥控）`。
- **本地 ↔ 远端后端切换自动收敛**：
  - 切换本机独立模式 ↔ 远端服务端档案（含启动恢复与删除当前档案回退本地）时，自动确保桌面端保持在 `desktop-native`（切回本地时强制退出 `remote-daemon`），并主动刷新/重新应用本机原生声卡列表与当前设备配置，做到零手动重配即插即播。
- **中性文案约束**：所有音质与缓存说明按网络带宽与存储空间场景描述，不使用特定操作系统或设备刻板推荐语。

---

## 四、验收清单

- [x] `crates/melo-audio-engine` 独立编译并通过全部单测（含 `ProgressiveFileSource` 边写边读、EOF、Seek 与取消/错误传播测试）。
- [x] 根仓 `melo` 与 `export_openapi` 编译通过且 `node ./scripts/api-docs/check-openapi.cjs` 零漂移。
- [x] `src-tauri` 在 `PKG_CONFIG=/usr/bin/pkg-config` 下 `fmt`、`clippy -D warnings`、`test` 全绿，且自动重新导出 `apps/web/src/desktop/bindings.ts`。
- [x] `NativePlayerState` 队列推进（`off`/`one`/`list`/`shuffle`、`next`/`previous`、音量静音夹紧、状态快照）具备完备 Rust 单元测试。
- [x] 前端三模式、旧 `'daemon'` 迁移、桌面防误触 UI 与本地/远端切换自动收敛通过 Vitest、`pnpm typecheck` 与 `pnpm lint:ts`。
