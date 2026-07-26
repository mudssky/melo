# Melo 远端部署指南

> 与 `docs/roadmap-remote-multi-device.md`、任务 `07-26-remote-deploy-hardening` / `07-26-daemon-auth` 配套。  
> **默认安全**：`daemon.host = 127.0.0.1`，鉴权关闭仅适合本机开发。  
> **找服务器 / 主机名**：见 [`docs/service-discovery.md`](./service-discovery.md)（发现仍须 token）。  
> **只读分享链**：见 [`docs/share-links.md`](./share-links.md)。

## 1. 威胁模型（先选场景）

| 场景 | 信任边界 | 必须 |
|---|---|---|
| **本机开发** | 仅本机进程 | 默认 loopback；可不启用 auth |
| **家庭局域网** | 同 Wi‑Fi 设备 | `host=0.0.0.0` **或** 局域网 IP + **auth 必开** + CORS allowlist |
| **公网 / 反向代理** | 不可信互联网 | 反代 **TLS 终结** + melo Bearer token + daemon 尽量只听 `127.0.0.1` |

**明确禁止**：无 auth 的 `0.0.0.0` 暴露。daemon 会在启动时硬拒（见排障表）。

TLS **不在** daemon 内做 ACME；由 Caddy/Nginx 等反代终结 HTTPS，daemon 侧保持内网明文 HTTP。

## 2. 配置开关速查

```toml
[daemon]
# 默认：仅本机
host = "127.0.0.1"
base_port = 38123
# 文档：local | network | disabled
docs = "local"
# 生产 / 手机浏览器访问时填写完整 Origin（含 scheme 与端口）
# cors_origins = ["https://music.example.com", "http://192.168.1.20:5173"]

[auth]
enabled = true
# 推荐用环境变量注入，勿把真实 token 写进仓库
# token = ""
```

```bash
export MELO_API_TOKEN='long-random-secret'
# 非空时覆盖 auth.token 并强制 auth.enabled=true
```

### CORS 模式状态机

| 条件 | 模式（启动日志 `cors_mode=`） | 行为 |
|---|---|---|
| `cors_origins` **非空** | `allowlist` | 仅精确匹配列表中的 Origin |
| 列表空且 `host` 为 loopback / `localhost` | `dev_predicate` | 允许本地 Vite / Tauri 开发 Origin |
| 列表空且 `host` 非 loopback | `deny_cross_origin` | **不**反射任何 Origin，浏览器跨域预检失败 |

允许头包含：`Authorization`、`Content-Type`、`Accept`、`X-Melo-Client-Id`（多客户端预留）。

启动日志示例（**不会**打印 token）：

```text
daemon_listening bind=0.0.0.0:38123 auth_enabled=true cors_mode=allowlist
```

## 3. 最小局域网步骤（两台设备）

假设 PC 跑 daemon +（可选）Web 构建；手机浏览器访问。

1. **准备 token**  
   `export MELO_API_TOKEN="$(openssl rand -hex 32)"`

2. **改配置**（示例 `config.toml`）：

   ```toml
   [daemon]
   host = "0.0.0.0"
   base_port = 38123
   # 手机访问的 Web 页面 Origin；纯静态托管时改成实际地址
   cors_origins = ["http://192.168.1.10:5173", "http://192.168.1.10:4173"]

   [auth]
   enabled = true
   # token 由 MELO_API_TOKEN 注入
   ```

3. **启动 daemon**  
   `melo daemon run`  
   - 若未开 auth / token 空 → 进程退出，消息含 `auth_required_for_non_loopback_bind`  
   - 成功则日志含 `bind=... auth_enabled=true cors_mode=allowlist`

4. **防火墙**  
   放行 `38123/tcp`（或你的端口）到局域网，不要对公网 0.0.0.0 裸奔。

5. **Web 客户端**  
   - Base URL 指到 `http://<pc-lan-ip>:38123`  
   - 请求头：`Authorization: Bearer <token>`  
   - 详见 `web-auth-client` 任务；浏览器 WS 可用 `?token=`（代理 access log 可能记 query，优先 TLS）

6. **探活**  
   `curl -s http://<pc-lan-ip>:38123/api/system/health`  
   health **允许匿名**；业务 API 无 token 应返回 `401` / `code=1401`。

## 4. 公网：Caddy 反代 + TLS（推荐）

Daemon 只绑 loopback，公网只暴露 Caddy。

```toml
[daemon]
host = "127.0.0.1"
base_port = 38123
cors_origins = ["https://music.example.com"]

[auth]
enabled = true
```

```bash
export MELO_API_TOKEN='...'
melo daemon run
```

**Caddyfile** 最小示例：

```caddyfile
music.example.com {
        encode gzip
        reverse_proxy 127.0.0.1:38123
        # 可选：额外 basicauth；仍建议保留 melo Bearer（API 客户端用 token）
        # basicauth /* {
        #         user $2a$14$...
        # }
}
```

- TLS 由 Caddy 自动申请/续期（或你已有证书）。  
- Cloudflare Tunnel 等可作为「可选用」隧道，**不能**替代 melo token。  
- 不要把 daemon 端口直接映射到公网。

### Nginx 示意

```nginx
server {
    listen 443 ssl http2;
    server_name music.example.com;
    # ssl_certificate ...;
    location / {
        proxy_pass http://127.0.0.1:38123;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Authorization $http_authorization;
    }
}
```

## 5. 排障表

| 现象 | 可能原因 | 处理 |
|---|---|---|
| 启动失败，`auth_required_for_non_loopback_bind` | `host` 非 loopback 且未开 auth / token 空 | `auth.enabled=true` 且设置 `auth.token` 或 `MELO_API_TOKEN` |
| HTTP `401` / `code=1401` | 未带或错 Bearer | 检查 `Authorization: Bearer …` 与 env 是否一致 |
| 浏览器 CORS 红字 / 预检失败 | Origin 不在 allowlist，或非 loopback 却空 `cors_origins` | 把页面 Origin **完整**写入 `cors_origins`；看启动日志 `cors_mode` |
| 本机 Vite 突然跨域失败 | 误填了错误 allowlist，或 host 改成非 loopback 却空列表 | 本机开发：`host=127.0.0.1` 且清空 `cors_origins` 回 `dev_predicate` |
| health 通但业务全挂 | 正常：health 匿名 | 业务接口必须带 token |
| 反代后 WS 失败 | 未转发 `Upgrade` / `Connection` | 按上文 Caddy/Nginx 示例补 WebSocket 头 |
| 担心 token 进日志 | access log / query | 优先 Authorization；TLS 后反代；勿把 token 打进应用日志（daemon 已脱敏） |

## 6. 相关链接

- 路线图：[`docs/roadmap-remote-multi-device.md`](./roadmap-remote-multi-device.md)
- 鉴权设计：`.trellis/tasks/07-26-daemon-auth/design.md`
- 示例配置：仓库根目录 `config.example.toml`（`[daemon]` / `[auth]` 注释）
