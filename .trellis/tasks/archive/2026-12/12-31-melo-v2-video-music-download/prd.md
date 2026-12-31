# YouTube / Bilibili 音乐与视频下载入库（含字幕转 LRC、MV 伴随流与 B 站弹幕）

> 状态：前后端、统一外部工具链、独立默认下载根与本机部署实测全部通过

## Goal

基于宿主机外部 `yt-dlp` + `ffmpeg` 与已落地的 **JobLoom 后台任务队列**，在 Melo v2 落地完整的视频/音乐下载入库闭环：

1. **优先最高音质原轨零二次转码**：`bestaudio` 保持原封装（`.m4a` / `.opus` / `.flac`）作为 Melo 主曲目文件，原生兼容全部音频引擎、转码、统计与歌单能力。
2. **两种下载形态**：
   - **纯音轨（一图流）**：仅下载最高音质原轨，封面默认用高清缩略图，并支持**指定第 N 秒由 `ffmpeg` 截取静帧作封面**；
   - **原轨 + 保留 MV 视频**：在保留最高音质原轨的同时，同目录落盘 `<曲名>.mv.mp4` 伴随视频，沉浸播放页支持一键切换「歌词 / MV」并与主音频进度精确同步。
3. **元数据防误覆盖与字幕转 LRC**：
   - 两步流「链接预解析 → 微调标题/艺人/目标目录/自定义字段 → 提交 JobLoom 后台下载（分 P/合集自动建 Batch Run）」；
   - 默认写入 `source_platform` / `source_url` / `source_id` / `uploader` 自定义字段并置 `scrape_locked = 1`；
   - 自动将视频自带的 SRT / WebVTT / B 站 JSON 字幕转为标准 `[mm:ss.xx]` LRC 歌词。
4. **B 站弹幕 sidecar 与沉浸页轻盈弹幕层**：
   - B 站视频可选同时拉取 `.danmaku.xml` 伴随文件；
   - 仅当当前曲目存在弹幕时，沉浸页底部控制栏显示 B 站风格 **「弹」开关按钮**，默认在顶部区域半透明飘过、不挡居中歌词（切到 MV 时叠加在 MV 画面上）。
5. **独立前端工作台**：左侧主导航新增 **「下载收歌」** 一级页面（上方解析与配置表单，下方 JobLoom 下载队列与历史）。

## Acceptance Criteria

- [x] SQLite 迁移 `20261231000019_media_downloads.sql` 与 `src/domain/download/`（工具检测、SRT/VTT/BCC→LRC、B 站弹幕 XML 解析、yt-dlp 预解析与原轨/MV/截帧/弹幕下载）落地并通过单元测试。
- [x] JobLoom 注册 `media_download` 队列与 `media_download_item` 处理器（加入 `fair_queues`），支持单曲与分 P/合集 Batch Run、重试与入库后自动增量扫描。
- [x] HTTP 接口 `/api/downloads/{status,probe,submit,tasks,tasks/{id}/retry}` 与 `/api/library/songs/{id}/{danmaku,mv}`（支持 Range 与媒体票据）落地并通过集成测试，OpenAPI 与前端 `schema.d.ts` 零漂移。
- [x] Web 端新增一级导航「下载收歌」(`DownloadView.tsx`)，支持解析预览、分 P 勾选、模式与截帧秒数配置、实时任务队列与一键播放。
- [x] 沉浸播放页 (`ImmersivePlayer.tsx`) 接入 B 站风格「弹」开关 + `DanmakuOverlay` 弹幕层 + 「MV / 歌词」同步切换（仅含弹幕/MV 的曲目展示），全量 `pnpm qa:ts`、`cargo clippy` 与本机实测通过。
