# 自托管原生部署、数据目录收口与曲库扫描体系完善

## Goal

将 Melo v2 打磨为开箱即用的个人自托管原生音乐服务（单二进制托管 Web + API，面向 Linux `systemd` / `self-hosted-compose/native-services`），并面向 75 GB / 7,500+ 首级别的真实大曲库完善多根目录管理、增量容错扫描、掉盘防误删、浏览器 Cookie 鉴权、HTTP 缓存与移动端 PWA/锁屏控制。

## Confirmed Decisions

- **1A（目录边界与真源）**：收口统一应用数据目录 `MELO_DATA_DIR`（`config.toml`、`melo.db`、`covers/`、`cache/streams/`、`plugins/`、`logs/`、`downloads/`）；曲库根目录列表以 SQLite `library_roots` 表为运行态真源，支持多目录与独立 `read_only` 开关，同时支持 `config.toml` 的 `library.roots` 启动同步合并。
- **2A（单二进制静态托管）**：默认内嵌 `apps/web/dist` 静态资源进 `melo` 二进制（`rust-embed`），同时保留 `daemon.web_dist_dir` 外部目录优先覆盖（SPA fallback，`/api/*` 永不回退 `index.html`）。
- **3A（大曲库扫描引擎）**：后台异步扫描任务 + 实时进度与单曲错误汇总 + `mtime + file_size` 增量跳过 + 单曲容错不中断全局 + 失效文件 Prune（带根目录缺失/空挂载掉盘保护）+ 可选启动增量扫与定时扫描间隔（不上 `inotify`）。
- **4A（Web 端管理与目录浏览）**：Web 端支持曲库根目录管理与手动输入/可视化点选服务端目录（`GET /api/system/fs/browse`，带路径穿越防御与可选允许根路径白名单）。
- **自托管安全与运维增强**：`POST /api/auth/session` + `HttpOnly; SameSite=Lax` Cookie 会话与前端 401 解锁页；封面 `ETag + Cache-Control + 304` 与音频流 `HEAD`/Range 加固；Media Session 锁屏切歌 + 轻量 PWA；`SIGTERM` 清理与 SQLite WAL checkpoint；`/api/health` + `/api/system/health` 扩展摘要；`melo db backup` 热备份；`deploy/` 下 `systemd` 内核只读沙盒与反代模板。
- **暂缓项**：外网按需实时转码（FLAC → Opus/MP3）保持暂缓，坚持零外部 FFmpeg 依赖与无损直出。

## Checklist

- [x] 数据目录收口（`MELO_DATA_DIR`）与配置项扩展（`daemon.web_dist_dir`、`library.roots` / `scan_on_startup` / `scan_interval_minutes` / `browse_allowed_roots`）
- [x] 数据库迁移 `library_roots` 表（SQLite + Postgres 对齐）与仓储 CRUD / 指纹查询 / 批量清理接口
- [x] 后台增量扫描引擎（`mtime+size` 跳过、单曲容错、掉盘保护 Prune、取消与进度快照、单目录 `read_only` 保护、启动/定时扫循环）
- [x] `HttpOnly` Cookie 会话认证（`GET /api/auth/status`、`POST/DELETE /api/auth/session`、`auth_middleware` & WS Cookie 认证）
- [x] 曲库根目录、异步扫描任务、服务端目录浏览、扩展 `/api/health` 与 `melo db backup` 热备份
- [x] 封面 `ETag / Cache-Control / 304` 缓存头与音频流 `HEAD` / Safari Range 加固
- [x] `melo daemon` 单二进制内嵌 Web UI 静态托管（`rust-embed` + `daemon.web_dist_dir` 外部覆盖 + SPA fallback）
- [x] `SIGTERM` 优雅停机取消活跃扫描并执行 SQLite WAL checkpoint
- [x] OpenAPI 与 `@melo/web` 类型契约同步；Web 端补齐 401 Token 解锁页、曲库目录与扫描管理面板（含服务端目录浏览器）、Media Session API 与 PWA manifest
- [x] 产出 `deploy/systemd/`、`deploy/caddy/`、`deploy/nginx/` 模板并更新 `docs/deploy-remote.md`
- [x] 单元测试、集成测试、真实只读曲库 `/mnt/data/MusicLibrary` 增量扫描 smoke 验证、`pnpm qa` 与 `cargo deny check` 全绿

## Verification

- `pnpm docs:api`
- `pnpm --filter @melo/web gen:api`
- `pnpm web:build`
- `pnpm qa`
- `cargo deny check`
- 使用真实曲库 `/mnt/data/MusicLibrary`（只读！）与临时数据库验证单二进制启动、增量扫描速度与原文件零修改
