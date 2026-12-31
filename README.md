# Melo

Melo 是一个面向个人曲库的 **Hi-Fi 本地音乐库、自托管音乐服务与跨平台客户端**（Rust 2024 + React 19 + Tauri v2）。

它以单进程 `melo daemon` 作为唯一的曲库与运行态真相来源，坚持**音频文件即元数据 / 封面 / 歌词真源**（支持外置 sidecar 优先与原子写回保护），一套服务同时驱动 **Web UI、Tauri v2 桌面端、CLI、TUI 与 MCP Server**。

## 核心特性

- **纯 Rust Hi-Fi 音频引擎与低延迟流式播放**
  - 内置 `symphonia + cpal + rubato` 原生解码与输出管线，零外部 `mpv` 依赖，支持输出设备枚举/切换与电平监控。
  - 自托管 Web 播放支持可选 `ffmpeg` 按需流式转码（省流 / 平衡 / 无损原档）与 LRU 磁盘缓存；服务端本机出声与浏览器/客户端出声清晰分离。
- **文件即真源的个人曲库**
  - SQLite（`sqlx`）索引 + 声明式 / Web UI 多曲库根目录管理、启动及定时后台增量扫描、全局只读保护与原子标签/封面/歌词写回。
  - 外置 sidecar 封面与歌词优先、内嵌标签编辑、OpenDAL 本地 `BlobStore` 歌单封面，内置 `beets` 曲库一键迁移（`melo db import-beets`）。
- **沉浸式播放与曲库体验**
  - 4 套可切换播放页皮肤、封面和谐极光背景、频谱可视化、深邃黑胶唱片动效、逐字歌词动效以及悬浮/画中画歌词。
  - 统一歌单与文件夹视图、5 种歌单格式导入导出、喜欢与半星评分、SmartQuery 检索、服务端持久化排序、听歌统计与多设备播放记录。
- **Tauri v2 原生桌面端**
  - 内嵌 `melo` sidecar（端口已存在则自动复用），集成系统托盘（默认最小化到托盘）、全局媒体快捷键、`souvlaki` 系统媒体控制（SMTC / MPRIS / NowPlaying）、原生文件夹选择与拖放直开。
  - 支持多远端自托管服务器 Profile 切换、三件套明文离线缓存池（音频 / 去重封面 / 歌词，Auto LRU + Pinned 保护 + 可读目录导出）与离线播放事件断网队列幂等补报。
  - 单 WebView 迷你胶囊模式（边缘磁吸 + 展开队列）与按需透明穿透桌面歌词独立窗口；支持基于 Ed25519 验签的 `tauri-plugin-updater` 静默更新。
- **AI Agent 与插件扩展**
  - CLI 全命令支持 `--format json` 机器可读输出，提供 `melo tools` 工具目录、`melo tasks wait` 阻塞等待与 `melo watch` NDJSON 实时事件流。
  - `melo daemon` 原生挂载 Streamable HTTP `/mcp` 端点，同时支持通过 `melo mcp` 启动 stdio MCP 服务，共享同一套 10 个控制工具。
  - 内置 `rquickjs` 沙盒插件运行时，支持音源/元数据插件扩展与一键收入本地曲库。

## 架构概览

```text
  Tauri v2 桌面端        Web UI (内嵌 SPA)        CLI / iocraft TUI        MCP Clients
  (Sidecar/远端/缓存)    (移动与桌面浏览器)       (遥控/脚本/终端)         (HTTP /mcp & stdio)
         \                     |                        |                     /
          +--------------------+------------+-----------+--------------------+
                                            |
                                            v
                                  melo daemon (Axum)
                         HTTP API · WebSocket · Streamable /mcp
                          /        |            |           \
                         v         v            v            v
               纯 Rust 音频引擎   SQLite    OpenDAL Blob    ffmpeg (可选)
               (symphonia/cpal)  (sqlx)     (封面缓存)      (按需转码流)
                                   |
                                   v
                         本地音频曲库与 Sidecar 文件
```

## 快速安装

### 桌面端应用（macOS / Windows / Linux）

- **GitHub Releases**：前往 [Releases](https://github.com/mudssky/melo/releases/latest) 下载对应平台安装包（macOS arm64 `.dmg`、Windows `*-setup.exe` 安装向导与 `*-portable.zip` 免安装绿色版、Linux `.AppImage` / `.deb`）。
- **Homebrew Cask（macOS Apple Silicon）**：

```bash
brew install --cask mudssky/tap/melo
```

> **macOS 首次打开提示**：当前桌面端未配置 Apple 商业公证证书，若 Gatekeeper 拦截启动，可执行 `xattr -rd com.apple.quarantine /Applications/Melo.app`（仅移除隔离属性，避免触碰受系统保护的 `com.apple.provenance`）后再打开。

### CLI 与自托管服务端（单二进制 `melo`）

**Homebrew（macOS arm64 / Linux amd64 & arm64）**：

```bash
brew install mudssky/tap/melo
```

**Scoop（Windows amd64）**：

```powershell
scoop bucket add mudssky https://github.com/mudssky/scoop-bucket
scoop install mudssky/melo
```

**一键安装脚本（Linux / macOS）**：

```bash
curl -fsSL https://raw.githubusercontent.com/mudssky/melo/master/scripts/install.sh | bash
```

**一键安装脚本（Windows PowerShell）**：

```powershell
irm https://raw.githubusercontent.com/mudssky/melo/master/scripts/install.ps1 | iex
```

**CLI 自更新（校验 `SHA256SUMS.txt` 后原子替换）**：

```bash
melo update --check
melo update
# 国内环境可选镜像前缀（也可设置 MELO_UPDATE_MIRROR）
melo update --mirror https://gh-proxy.org/
```

## 快速上手

### 1. 本机快速启动

```bash
# 启动后台 daemon（默认监听 127.0.0.1:38123，内置完整 Web UI）
melo daemon start

# 查看状态与访问地址
melo daemon status
```

打开浏览器访问 `http://127.0.0.1:38123` 即可使用 Web UI，或者直接在终端里操作：

```bash
# 直接打开音频文件或目录并进入 TUI
melo /path/to/Music
melo /path/to/track.flac

# 启动终端 TUI 遥控界面
melo tui
```

### 2. 自托管部署（单二进制内嵌 Web UI）

`melo` 正式二进制已默认内嵌构建好的 Web SPA，单文件即可部署：

1. 复制 [config.example.toml](./config.example.toml) 为 `config.toml`，将 `[daemon] host` 设为 `0.0.0.0`（或局域网 IP），配置 `[[library.roots]]`（建议开启 `read_only = true` 保护原文件）与 `[library] scan_on_startup = true`。
2. 绑定非本机地址时必须启用鉴权：设置 `[auth] enabled = true`，并通过环境变量 `MELO_API_TOKEN` 注入强随机 Token。
3. 使用 `deploy/systemd/`、`deploy/caddy/` 或 `deploy/nginx/` 下的模板运行与反代，完整指南见 [docs/deploy-remote.md](./docs/deploy-remote.md)。

## 常用 CLI 命令

### 播放与队列控制

```bash
melo play | pause | toggle | next | prev | stop
melo status
melo player volume 60
melo player mute | unmute
melo player seek +15s
melo player mode repeat all
melo player mode shuffle on

melo queue show
melo queue play 0
melo queue add 12 34
melo queue move 3 0
melo queue clear
```

### 曲库、歌单与数据库

```bash
melo library scan /mnt/data/MusicLibrary
melo library search "artist:Aimer"
melo library stats
melo track content --song-id 1 --format json

melo playlist list
melo playlist create Favorites
melo playlist load Favorites --play
melo playlist sync

melo db doctor
melo db backup ./melo-backup.db
melo db query "SELECT id, title, artist FROM songs LIMIT 20"
melo db import-beets --src ./beets.db
```

### Daemon 管理与 Agent / 自动化

```bash
melo daemon start | stop | restart | status | logs --tail 50 | doctor --json | ps
melo daemon docs --print            # 打印 /api/docs/ 与 OpenAPI 入口
melo config show                    # 打印脱敏后的生效配置

# Agent / 脚本友好接口
melo tools --format json            # 获取机器可读工具目录
melo bootstrap --format json        # 只读获取完整会话快照
melo tasks wait --timeout-ms 60000  # 阻塞等待扫描等后台任务结束
melo watch --events library,player  # 订阅 NDJSON 实时事件流
```

## AI Agent / MCP 接入

Melo 提供两种等价的 MCP 接入方式，共享同一套 10 个播放/曲库/歌单控制工具：

1. **原生 Streamable HTTP `/mcp`（推荐，自托管与桌面端开箱即用）**：
   - `melo daemon` 默认开启 `[mcp] http_enabled = true`，端点地址为 `http://<host>:<port>/mcp`。
   - 复用 `[auth]` Bearer Token 鉴权（请求头携带 `Authorization: Bearer <MELO_API_TOKEN>`）。
2. **stdio 子命令 `melo mcp`**：
   - 适用于本地 stdio MCP 客户端（配置 `"command": "melo", "args": ["mcp"]`），通过环境变量 `MELO_BASE_URL` 与 `MELO_API_TOKEN` 连接目标 `melo daemon`。

## 配置与环境变量

Melo 默认使用 TOML 配置（完整注释见 [config.example.toml](./config.example.toml)），支持按“默认配置 → 配置文件 → 环境变量”分层覆盖。

| 环境变量 | 说明 |
| --- | --- |
| `MELO_DATA_DIR` | 统一应用数据根目录（配置、SQLite、日志、转码/封面缓存默认落在此目录下） |
| `MELO_CONFIG_PATH` | 显式指定 `config.toml` 文件路径 |
| `MELO_DB_PATH` | 覆盖 SQLite 数据库文件路径 |
| `MELO_BASE_URL` | CLI / `melo mcp` 连接的目标 daemon 地址（默认自动读取本机注册状态） |
| `MELO_API_TOKEN` | 静态 Bearer Token（非空时自动启用 `[auth]` 鉴权） |
| `MELO_UPDATE_MIRROR` | `melo update` 下载镜像前缀（如 `https://gh-proxy.org/`） |
| `MELO_<SECTION>__<KEY>` | 逐项覆盖任意 TOML 配置键（例如 `MELO_PLAYER__VOLUME=80`） |

## 从源码构建与开发

### 环境要求

- **Rust**：`1.87+`（Edition 2024）
- **Node.js & pnpm**：Node `22+`、`pnpm 10+`
- **Linux 编译依赖**：
  - 服务端 / CLI：`libasound2-dev pkg-config`
  - Tauri 桌面端：另需 `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev`

### 常用开发脚本

```bash
pnpm install

# 前端 Web SPA（apps/web，Vite 默认代理 /api -> 127.0.0.1:38123）
pnpm web:dev
pnpm web:build

# Tauri v2 桌面端（src-tauri）
pnpm desktop:dev          # 编译 debug sidecar 并启动桌面开发
pnpm desktop:check        # 校验 sidecar 与 src-tauri 编译
pnpm desktop:build        # 编译 release sidecar、Web SPA 与系统安装包

# 质量门禁与契约校验（提交前必跑）
pnpm qa                   # Biome + tsc + Vitest + rustfmt + clippy + nextest + OpenAPI 漂移检查
pnpm docs:api             # 路由或 DTO 变更后刷新 docs/openapi/melo.openapi.json
pnpm version:check        # 校验仓库 5 处清单版本一致
pnpm deny:rs              # Rust 依赖漏洞与许可证审计
```

> 桌面端开发、Sidecar 打包与排障细节见 [src-tauri/README.md](./src-tauri/README.md)。

## 延伸文档

- [config.example.toml](./config.example.toml) — 完整 TOML 配置参考
- [docs/deploy-remote.md](./docs/deploy-remote.md) — 自托管部署与反代指南
- [src-tauri/README.md](./src-tauri/README.md) — Tauri v2 桌面端架构与构建说明
- [docs/DESIGN.md](./docs/DESIGN.md) — 前端视觉设计规范
- [docs/plugins/melo-plugin.d.ts](./docs/plugins/melo-plugin.d.ts) — `rquickjs` 插件 SDK 类型定义
- [docs/openapi/melo.openapi.json](./docs/openapi/melo.openapi.json) — OpenAPI 契约文件
