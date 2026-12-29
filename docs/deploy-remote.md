# Melo v2 自托管原生部署指南

Melo v2 针对个人 Linux 服务器（如 `systemd` / `native-services`）提供**单二进制原生部署**：编译时默认把 `apps/web/dist` 前端静态资源内嵌进 `melo` 可执行文件，单个进程同时提供 Web 界面、HTTP/WS API 与 `/api/health` 探针，零外部动态库依赖。

## 1. 目录设计原则（数据目录 vs 曲库目录彻底解耦）

- **统一应用数据目录（`MELO_DATA_DIR`）**：默认推荐 `/var/lib/melo`。`config.toml`、`melo.db`、`covers/`、`cache/streams/`、`plugins/`、`logs/`、`downloads/` 全部收口于此，备份与迁移只需管理这一个目录。
- **独立曲库根目录（`library_roots`）**：原始音频目录（如 `/mnt/data/MusicLibrary`）保持完全独立，通过 SQLite `library_roots` 表管理，支持登记多个目录并为每个目录单独设置 `read_only` 保护；也可在 `config.toml` 的 `[[library.roots]]` 中做声明式初始化（daemon 启动时幂等同步合并）。

## 2. 构建单二进制产物（含内嵌 Web UI）

```bash
# 1. 先构建前端静态产物到 apps/web/dist
pnpm web:build

# 2. 编译 Rust release 二进制（build.rs 自动将 apps/web/dist 嵌入单二进制）
cargo build --release --bin melo

# 产物位于 ./target/release/melo
```

> 若运维阶段需要临时替换前端静态文件而不想重新编译，可设置 `daemon.web_dist_dir` 或环境变量 `MELO_DAEMON__WEB_DIST_DIR=/path/to/dist` 优先覆盖内嵌资源。

## 3. Linux `systemd` 原生部署（带内核级曲库只读沙盒）

仓库已在 `deploy/systemd/` 提供可直接复用的模板：

1. 安装二进制与配置：

   ```bash
   sudo install -m 0755 target/release/melo /usr/local/bin/melo
   sudo mkdir -p /etc/melo /var/lib/melo
   sudo cp deploy/systemd/melo.env.example /etc/melo/melo.env
   sudo chmod 600 /etc/melo/melo.env
   # 编辑 /etc/melo/melo.env，填入 openssl rand -hex 32 生成的 MELO_API_TOKEN
   ```

2. 可选在 `/var/lib/melo/config.toml` 声明初始曲库与目录浏览器白名单：

   ```toml
   [library]
   read_only = true
   scan_on_startup = true
   scan_interval_minutes = 360
   browse_allowed_roots = ["/mnt/data"]

   [[library.roots]]
   path = "/mnt/data/MusicLibrary"
   name = "主曲库"
   read_only = true
   ```

3. 注册并启动服务（`deploy/systemd/melo.service` 通过 `ProtectSystem=strict` + `ReadOnlyPaths=/mnt/data/MusicLibrary` 在内核层锁死原曲库只读）：

   ```bash
   sudo cp deploy/systemd/melo.service /etc/systemd/system/melo.service
   sudo systemctl daemon-reload
   sudo systemctl enable --now melo
   ```

## 4. 反向代理与浏览器安全会话

- **反代模板**：见 `deploy/caddy/Caddyfile.example` 与 `deploy/nginx/melo.conf.example`。
  - 务必对 `/api/library/songs/*/stream` 关闭缓冲（Caddy `flush_interval -1` / Nginx `proxy_buffering off`），避免大体积 FLAC 缓冲阻塞起播与拖动；
  - 务必透传 `X-Forwarded-Proto`，以便 Melo 在 HTTPS 下自动为会话 Cookie 加上 `Secure` 属性。
- **鉴权方式**：
  - **浏览器同源访问**：首次打开触发解锁页，输入 `MELO_API_TOKEN` 后调用 `POST /api/auth/session` 换取 `HttpOnly; SameSite=Lax` 的 `melo_session` Cookie。服务端在 SQLite `auth_sessions` 表中仅存会话 ID 摘要与当前令牌指纹（不存明文令牌），因此**服务升级重启无需重输令牌**；登出立即吊销，轮换 `MELO_API_TOKEN` 后旧会话自动作废。同源 API、`<audio>` 音频流、封面 `<img>` 与 WebSocket 均自动带 Cookie，**不在反代访问日志暴露明文 Token**。
  - **CLI / TUI / MCP / 桌面端**：继续使用 `Authorization: Bearer <token>`。
  - **非 loopback 硬保护**：若未开启鉴权直接监听非 `127.0.0.1`，daemon 会直接拒绝启动。

## 5. 运维探针、大曲库扫描与热备份

- **健康探针（免鉴权，适配 Gatus / Homepage）**：

  ```bash
  curl -fsS http://127.0.0.1:38123/api/health
  # 返回 { status, instance_id, version, uptime_seconds, db_ok, scanning }
  ```

- **大曲库扫描保障**：
  - 后台异步扫描 + 实时进度与取消，按 `(file_size, file_mtime)` 增量跳过未改动文件；
  - 单曲损坏自动隔离记录，不中断其余曲目；
  - 失效文件自动清理，但遇到根目录不存在或挂载点变空时自动触发**掉盘保护**，绝不误清空数据库曲库与歌单。
- **在线不停服热备份（SQLite `VACUUM INTO`）**：

  ```bash
  MELO_DATA_DIR=/var/lib/melo melo db backup /mnt/backup/melo-$(date +%F).db
  ```

- **优雅停机**：`systemctl stop/restart melo` 发送 `SIGTERM` 后，daemon 会自动取消活跃扫描任务、落盘播放会话并执行 `PRAGMA wal_checkpoint(TRUNCATE)`。
