# Melo v2 架构重构与跨平台重写路线图

## 目标与范围

将 Melo 重构为**本地高音质播放内核 + `rquickjs` 可插拔生态 + 现代跨端界面**的个人音乐中枢：

- **单一真源（音频文件优先）**：元数据、封面与带时间轴的 LRC 歌词优先内嵌在音频文件本体，降低曲库与特定播放器软件的耦合。
- **后端先重构，再彻底重写前端**：收敛历史技术债（双套 SQLite 驱动、手写 MCP JSON-RPC、手写多模块 `ratatui`、裸 CSS 前端），前后端依赖统一升级至最新稳定版。
- **桌面端高音质 + 一套 UI 覆盖桌面与 Web**：保留 `Tauri v2 + React SPA`（由 Rust daemon 负责解码与本地高解析/独占音频直出，UI 与音质解耦），不引入 Flutter 双语言割裂。

- Schema 版本：`v1`
- 命名模式：`version`
- 检查点策略：`milestone`

## 暂缓与非目标

- **不做 `beets` 查询与模板兼容**：通过音频文件内嵌标签与上游整理工具天然解耦，不再在播放器侧维护 `beets` 方言兼容层；曲库目录自动整理（`organize`）延后至 v2.3 之后再按个人目录规范独立评估。
- **专注个人自用场景**：v2.0 移除多用户/角色鉴权（`authz`）、外链分享（`share_links`）与多客户端在线列表（`presence`），保留极简单 Token 个人鉴权（本机 loopback 免登 + 远端 Bearer Token）；`cli db query` 保留并迁移至 `sqlx` 只读连接。
- **纯 Rust 零外部动态库默认构建（方案 A，彻底告别 MPV）**：移除 `libmpv2`、`mpv_backend` 与 Windows `build.rs` 导入库脚本，音频默认走纯 Rust `symphonia 0.6 + cpal 0.18 + rubato 5.2`；网络 TLS 统一走 `rustls`，仅 SQLite（`sqlx` bundled）与 QuickJS（`rquickjs` bundled）使用 Cargo 内嵌静态编译 C 内核，无任何外部系统动态库安装要求。
- **主仓不内置商业音乐平台逆向代码**：QQ 音乐、网易云等国内音源、歌词与刮削统一经 `rquickjs` 沙盒外部插件接入，主仓只维护契约与安全护栏。
- **独立移动端原生 App 暂缓**：v2 阶段优先通过响应式 Web 兼顾手机遥控与串流，待桌面与插件平台稳定后再按需评估 Capacitor 或独立端。
- **暂不默认引入 PostgreSQL 运维依赖**：v2.0 以单一 `sqlx`（SQLite WAL + FTS5）+ Repository Trait 隔离层交付，保留 `--features postgres` 与 `migrations/postgres/` 扩展位，不提前背负双库维护成本。

## v2-0-foundation

完成工程基座与后端核心底座重写：
1. 升级 Rust/TS 全量依赖与门禁（Rust `edition 2024`、去除 `lofty` fork 切回官方 `0.26.0`、彻底移除 `libmpv2` 与 `build.rs`、`lefthook`、`cargo-deny`、`betterleaks`）——**已完成归档**；
2. 配置层迁移至 `Figment`；移除 `rusqlite` 与 `sea-orm` 双套并存，统一为 `sqlx`（SQLite WAL + FTS5）+ `sqlx::migrate!()` + Repository Trait 隔离层（`cli db query` 迁至 `sqlx` 只读保留），同步砍掉多用户/分享/在线状态与 `runtime_templates`，做实内嵌元数据/封面/LRC 歌词原子写回（临时文件校验 + 原子替换）与可选只读保护开关；
3. 重构 `PlayerBackend` 与队列状态机，落地纯 Rust `symphonia 0.6 + cpal 0.18 + rubato 5.2` 播放内核（默认共享高精度重采样 + 一键独占 Bit-Perfect + 首版 Gapless 无缝切歌 + 预留实时电平/频谱旁路通道）。

## v2-1-plugin-and-api

用嵌入式 `rquickjs` 沙盒替换原有 `wasmtime` 插件系统（单目录 `plugins/<id>/manifest.json + index.js`），开放 5 类核心扩展点（数据源、歌词源、元数据/封面刮削、Scrobbler、歌单导入），严格施加 `permissions.domains` 域名白名单与超时/内存护栏并提供 `.d.ts` 契约和示例插件，支持在线音源边播边缓存与**一键收入本地曲库（下载原音质 + `lofty` 自动内嵌标签/封面/LRC 歌词）**；重构 v2 HTTP/WebSocket API（本机免登 + 远端单 Bearer Token）与 `utoipa` OpenAPI 导出，用官方 `rmcp` 替换手写 MCP 协议并收敛为 ~10 个高内聚工具。

## v2-2-tui-iocraft

彻底移除原有手写 `ratatui` 多模块代码，采用声明式组件框架 `iocraft` 重写**极简轻量终端遥控器**（正在播放 + 实时同步歌词 + 队列 + 模糊搜歌切歌），不做重型后台管理；保持 CLI 非 TTY 与 `--json` 管道调用顺畅。

## v2-3-desktop-web-rewrite

将主要精力投入**桌面端、统一 React SPA 前端与个人自托管原生部署**：
1. **Web 前端彻底重写（已完成）**：先产出 `DESIGN.md` 与可交互视觉原型并评审确认，删除旧 `apps/web`，按 Tailwind v4 + TanStack Query + `openapi-typescript`/`openapi-fetch` + `cmdk` 重写统一界面并内置换肤中心；
2. **自托管原生部署、数据目录收口与曲库扫描体系（当前优先）**：收口单一 `MELO_DATA_DIR` 应用数据目录与独立多曲库根目录（`library_roots`）管理；`melo daemon` 默认内嵌 `apps/web/dist` 单二进制托管（支持 `daemon.web_dist_dir` 外部覆盖）；升级大曲库后台增量扫描（`mtime+size` 跳过、进度推送、单曲容错、失效清理与掉盘保护、可选启动/定时扫）；补齐 `HttpOnly` Cookie 登录闭环、封面 `ETag/Cache-Control` 与 Safari Range/`HEAD` 加固、Media Session + PWA、`SIGTERM` 清理与 `melo db backup` 热备份、以及 `systemd` 内核级只读沙盒与反代模板；
3. **Tauri v2 桌面壳与自动更新/发版 CI**：升级 `src-tauri` 至 Tauri 2.13+（`edition 2024` + `tauri-specta` 强类型 IPC），落地自动更新与多平台发版 CI，并预留悬浮 Mini Player（P2）；
4. **服务端按需音频转码与多端码率/省流策略（待讨论）**：Web 端自托管听歌支持默认省流有损转码（如 Opus/AAC，相比原文件 FLAC 带宽降约 10 倍）并可随时切回原音质无损直出；同步评估转码引擎（可选外部 `ffmpeg` vs 纯 Rust 编码器）、转码 LRU 缓存与 Range 拖动；
5. **桌面端远端服务端连接、边听边缓存与离线下载兜底（待讨论）**：允许 Tauri 桌面端直接连接自托管 `melo` 服务端（无须每台电脑同步 75 GB 全库），听过的曲目自动本地缓存（支持选择缓存格式，默认原文件无损如 FLAC，带 LRU 容量治理），并支持按歌单或全量离线下载作为连不上服务端时的兜底保险。

## v2-5-desktop-native-adaptation

聚焦 **Tauri v2 桌面端原生深度适配**（目标版本 `v2.6.0`），彻底打破“WebView 套壳”局限：
1. **厘清本地/远端架构边界（`01-01-melo-v2-desktop-native-adaptation`）**：明确本地模式（启本机 sidecar，2 种出声通道）与远端模式（停本机 sidecar、单服务端数据源，3 种出声通道）的进程、数据与 HTTP/IPC 边界；
2. **共享原生音频引擎与三模式播放（`01-01-melo-v2-desktop-native-audio-engine`）**：抽取 `crates/melo-audio-engine` 内嵌进 `src-tauri`，实现远端模式零 sidecar 下的本机纯 Rust 高音质播放（支持 Progressive 流式解码、独占 Bit-Perfect 与 Gapless），并拆清「本机原生 / 本地浏览器 / 远端主机扬声器」三档出声通道；
3. **原生引擎真实 FFT 频谱（`01-01-melo-v2-desktop-native-fft-spectrum`）**：在共享音频引擎引入无锁 `realfft` 抽头，经 Tauri `Channel` 按窗口可见性动态推送频谱帧，前端抽象统一 `SpectrumSource`；
4. **远端离线缓存闭环与本地曲库显式迁移（`01-01-melo-v2-desktop-offline-cache-and-migration`）**：打通播放查缓存优先 + 边播边存、合并流式与缓存音质策略、区分 Auto LRU 与 Pinned 永久离线，并提供显式从远端缓存迁移到本地音乐目录的工具；
5. **独立透明悬浮歌词窗全面接管（`01-01-melo-v2-desktop-lyrics-window-takeover`）**：桌面端统一用独立透明穿透窗替代 WebView 内部浮层，补齐逐字扫色、位置/尺寸记忆与跨平台交互打磨；
6. **桌面端专属交互与系统集成专项巡检（`01-01-melo-v2-desktop-shell-ux-audit`）**：统一收口远端拖放直传、迷你胶囊窗、系统媒体中心/快捷键、休眠唤醒声卡恢复与标题栏/全屏细节；
7. **WebUI 模式与多档 WebView 内存治理策略（`01-01-melo-v2-desktop-webui-and-memory-policy`）**：支持「隐藏常驻 / 闲置销毁 / 关闭即销毁 / 纯 WebUI 托盘模式」多档策略，关闭 WebView 后可通过系统浏览器打开当前服务端 WebUI，同时保持后台播放、托盘与全局媒体键不断链。
