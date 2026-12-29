# 文件夹歌单视图与多格式歌单导入/导出（已完成并验收）

## Goal

在进入 Tauri v2 桌面端开发（`12-29-melo-v2-tauri-desktop`）之前，解决个人本地曲库迁移至 Melo 后的两个核心歌单痛点：
1. **文件夹即歌单**：大量历史曲库直接用目录层级分类（如 `/mnt/data/MusicLibrary` 下的 `ChineseSongs`、`AnimeSongs`、`VocaloidCN`、`GalgameSongs`、`LoveLive` 等 20 个一级主题目录），如何在不破坏只读曲库、不手工重建的前提下自然当作歌单来听与管理；
2. **外部歌单格式导入/导出**：兼容既有歌单文件（例如 `/mnt/data/MusicLibrary/Others/playlist/` 下现存的 18 份 Windows 绝对路径 `.m3u8`）以及主流播放器/工具导出的歌单格式，并支持跨平台路径重映射与无损导出备份。

## Confirmed Decisions (2026-12-29)

1. **文件夹歌单范围**：默认**递归包含子目录**（例如 `Singer` 包含其下全部歌手与专辑），同时支持在单个固定文件夹歌单上切换「仅当前层」。
2. **首版格式矩阵**：一次落地完整集合 —— **M3U/M3U8 + Melo JSON + PLS + XSPF + CSV**（含跨平台四级路径回退解析与导入前 Dry-Run 预览）；WPL/ZPL/FPL 暂不做，CUE 分轨单列议题不混入普通歌单。
3. **导入触发方式**：采用**手动导入**为主（支持网页上传本地文件，也支持直接在网页浏览服务器曲库目录一键批量导入 `.m3u8` 等文件），不默认在扫描阶段自动同步外部 `.m3u8` 文件，避免目录结构差异带来的不可控外部依赖。

## Real-World Library Context

经只读检查 `/mnt/data/MusicLibrary`：
- 顶层存在 20 个按风格/语种/来源组织的目录（`AbsoluteMusic`、`Album`、`AnimeBgm`、`AnimeSongs`、`ChineseSongs`、`EnglishSongs`、`GalgameBgm`、`GalgameSongs`、`Instrumental`、`JapaneseSongs`、`Karaoke`、`KoreanSongs`、`LoveLive`、`Others`、`Singer`、`TrashSongs`、`VocaloidBgm`、`VocaloidCN`、`VocaloidJP`、`Vtuber`）。
- `Others/playlist/` 下已存在 18 个历史 `.m3u8` 文件，条目采用 Windows 绝对路径（如 `D:\BaiduSyncdisk\MusicLibrary\VocaloidCN\...`）与 CRLF 换行，迁移到 Linux/NAS 后绝对路径前缀已失效，但相对曲库根的路径仍然一一对应。

## Design Principles & Discussion Points

### 1. 文件夹如何处理成歌单？

推荐采用 **「原生态文件夹浏览 + 文件夹动态歌单（Smart/Folder）+ 一键快照」** 三层渐进方案，默认不写盘、完全兼容 `read_only = true` 曲库：

1. **原生态「文件夹」视图（零配置、实时同步）**：
   - 侧边栏提供「文件夹」视图，按已配置的 `library_roots` 展示真实目录树（支持展示直接子文件或递归全部子目录曲目）；
   - 任意目录卡片/节点都可直接「播放全部 / 随机播放 / 加入队列」，像歌单一样用，且新增或移动歌曲后下一次扫描自动生效，无需维护。
2. **「将目录固定为动态歌单」（Pinned Folder Playlist / Smart Playlist）**：
   - 支持把常用目录（例如 `VocaloidCN`、`AnimeSongs`、`Singer/周杰伦`）一键固定到左侧「歌单」区域，本质上是绑定 `root_id + relative_dir_prefix (+ recursive)` 的动态歌单；
   - 还可选择「一键批量将某个曲库根的一级子目录固定为歌单」（可排除 `Others` / `TrashSongs`），3 秒完成老曲库目录到歌单栏的迁移。
3. **「快照为普通歌单」（Static Snapshot）**：
   - 当用户想对某目录做手工删减、拖拽重排、跨目录混编时，可一键复制为可自由编辑的静态歌单（持久化在 SQLite `playlists` / `playlist_items`）。

**待讨论**：
- 文件夹歌单是否默认「递归包含子目录」（如 `Singer/某歌手/某专辑`）还是可选开关？
- 扫描发现根目录有多个一级子目录时，是否提供「向导式一键固定」，还是默认全部自动显示在「文件夹」分区里、按需手动 Pin 到歌单栏？

### 2. 应该支持哪些歌单格式（导入 / 导出）？

| 优先级 | 格式 | 典型来源 | 导入 | 导出 | 说明 |
| --- | --- | --- | --- | --- | --- |
| **P0（首版必做）** | **M3U / M3U8**（含 `#EXTM3U` / `#EXTINF`） | foobar2000、MusicBee、beets、VLC、Navidrome、现有 `Others/playlist/*.m3u8` | 是 | 是（默认 UTF-8 相对路径，可选绝对路径） | 事实上的跨平台通用标准，覆盖 90%+ 本地与自托管音乐播放器 |
| **P0（首版必做）** | **Melo JSON** | Melo 自身备份/跨实例迁移 | 是 | 是 | 保留歌单描述、动态规则、排序、喜欢/评分等完整元数据，无损往返 |
| **P1（首版或紧随其后）** | **PLS** | Winamp、foobar2000、MPD、AIMP、网络电台 | 是 | 可选 | INI 风格（`File1=` / `Title1=`），解析极简单，兼顾老曲库与电台流 |
| **P1（首版或紧随其后）** | **XSPF (`.xspf`)** | VLC、Clementine、Strawberry、ListenBrainz | 是 | 可选 | 标准 XML 歌单格式，天然带 `location` + `title` / `creator` / `album`，路径丢失时最容易按元数据回捞 |
| **P1（跨平台迁移桥）** | **CSV**（标题/歌手/专辑/路径） | Exportify、Soundiiz、TuneMyMusic、网易云/QQ音乐第三方导出工具 | 是 | 是 | **从在线流媒体平台迁移本地曲库的最佳通用桥梁**（通过 `title + artist` 模糊/规范化匹配本地已入库歌曲） |
| **暂不混入（单独边界）** | **WPL / ZPL / FPL** | Windows Media Player / foobar 私有二进制 `.fpl` | 否 | 否 | WPL/ZPL 使用率极低；`.fpl` 为私有二进制格式，foobar 可一键另存为 `.m3u8` |
| **语义区分（另议）** | **CUE (`.cue`)** | 整轨抓轨 FLAC/APE/WAV 分轨表 | 单独议题 | 否 | CUE 本质是「单文件多曲目时间轴分轨」，不是歌单列表，应归入曲库扫描/分轨虚拟曲目议题而非歌单导入 |

### 3. 跨平台路径解析与匹配策略（关键体验点）

针对你现存的 `D:\BaiduSyncdisk\MusicLibrary\VocaloidCN\xxx.flac` 这类 Windows 导出的 `.m3u8` 迁到 Linux `/mnt/data/MusicLibrary/...` 的典型场景，导入引擎应采用**四级回退解析 + 导入前预览确认（Dry-Run）**：

1. **直接路径 / 相对路径匹配**：统一归一化 `\` → `/`，支持相对歌单文件目录或相对 `library_root` 解析；
2. **自动前缀重映射（Path Prefix Remap）**：
   - 自动检测并剥离旧前缀（如 `D:/BaiduSyncdisk/MusicLibrary/`），按后缀逐段尝试拼接到当前已登记的 `library_roots`（也可允许用户在预览弹窗里手工填一个「旧根路径替换规则」）；
   - 像你 `Others/playlist/*.m3u8` 的 18 个文件，通过前缀重映射可实现接近 100% 精准命中；
3. **文件名唯一匹配**：若文件被挪过目录，在库中按文件名（忽略扩展名或严格匹配，含常见重编码 `.flac`↔`.mp3` 可选）唯一匹配；
4. **元数据回捞（`#EXTINF` / XSPF / CSV）**：按规范化 `artist + title`（去括号、全半角/繁简兼容可选）匹配曲库曲目，存在多候选时在预览页标黄供用户确认，未命中项汇总报告而不是静默丢弃。

### 4. 自动发现曲库内 `.m3u8` 歌单 vs 手动导入？

- **待讨论**：曲库扫描时发现目录里有 `.m3u` / `.m3u8`（如 `Others/playlist/*.m3u8`）：
  - **选项 A（手动导入为主，推荐默认）**：在「歌单 → 导入歌单」支持**上传本地文件**或**直接从服务器曲库浏览选择 `.m3u8` 文件/批量导入某个目录**，导入后以 Melo 数据库为真源，不回写原 `.m3u8`；
  - **选项 B（可选自动同步外部 `.m3u8`）**：配置开启后，扫描曲库顺便将发现的 `.m3u8` 镜像为只读外部歌单（类似 Navidrome 的 Auto-Import Playlists）。

## Checklist

- [x] 与用户确认文件夹歌单交互形态（独立文件夹视图 / 一键 Pin 动态歌单 / 静态快照）及默认递归策略
- [x] 与用户确认首版支持的歌单导入/导出格式集合（M3U/M3U8、JSON、PLS、XSPF、CSV）与手动导入为主策略
- [x] 数据库复用 `playlists` 表（`kind = 'folder'` + `source_kind = 'folder'` + `source_key` JSON `FolderPlaylistSpec`，免额外 migration 且无缝兼容既有库）
- [x] 后端歌单解析器（M3U/M3U8/PLS/XSPF/CSV/JSON）+ 跨平台路径重映射 + Dry-Run 预览与导入/导出 HTTP API + OpenAPI 刷新
- [x] Web 端「文件夹」浏览视图、一键固定/转歌单、以及歌单导入预览（含未命中/重映射提示）与导出 UI
- [x] 使用脱敏/临时副本样本覆盖测试（含 Windows 反斜杠 `.m3u8` 路径重映射用例）与 `pnpm qa` 全绿

## Verification Summary (2026-12-29)

- `pnpm web:build && pnpm qa && cargo deny check` 全绿（Rust 491 passed / 2 skipped，TS 17 + 29 = 46 passed，Clippy 0 warnings，Biome 0 warnings，OpenAPI 0 漂移，`cargo deny` 全 ok）。
- 本机 `ser8` 热更新 `melo.service` 只读实测 `/mnt/data/MusicLibrary`：`GET /api/library/folders` 返回 19 个含音频子目录、3,394 首歌曲；`GET /api/playlists/import/server-files` 扫出 `Others/playlist` 下全部 18 个 `.m3u8`；`VocaloidCN.m3u8`（Windows 绝对路径）零配置 Dry-Run 匹配 **218 / 218（100% 命中，0 歧义，0 缺失）**。
