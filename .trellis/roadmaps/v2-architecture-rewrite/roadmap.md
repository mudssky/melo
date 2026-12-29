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

将主要精力投入**桌面端与统一 React SPA 前端**：**先产出 `DESIGN.md` 与可交互视觉原型并评审确认**（方案 C：日常克制高密度工作台 + 播放/歌词切沉浸唱片氛围风，曲库表格采用受控虚拟滚动与表头吸顶），确认后再**彻底删除旧 `apps/web`**，按 `project-standards` 的 `react-spa`（Tailwind v4 + shadcn/ui + TanStack Router/Query + `openapi-typescript`/`openapi-fetch` + `cmdk`）重写统一界面；同步升级 `src-tauri` 至 Tauri 2.13+（`edition 2024` + `tauri-specta` 强类型 IPC），由 Rust 原生层承载本地高解析/独占音频直出、本地文件选择、系统托盘与全局媒体键，完成桌面本地播歌与远程 Web 控制端到端验收。
