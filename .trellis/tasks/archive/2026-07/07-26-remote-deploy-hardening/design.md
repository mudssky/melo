# 设计：远端部署硬化

> 父 design §5；bind 硬规则以 `daemon-auth` 为准。

## 1. 方案决策

| 主题 | 决策 |
|---|---|
| TLS | **反代终结**（Caddy/Nginx）；daemon 内网明文 HTTP |
| 默认 bind | 保持 `127.0.0.1`；局域网须改配置并开 auth |
| CORS | 生产：**显式 allowlist**；禁止反射任意 `Origin` |
| 开发 | 保留对 `localhost` Vite 端口与 `tauri://` / `http://tauri.localhost` 的宽松谓词 **或** 仅当 `cors_origins` 为空且 bind loopback 时启用「dev 谓词」 |
| 公网 | 必须：反代 TLS + auth token + 尽量不直接暴露 daemon 端口 |

### CORS 模式状态机

```
if cors_origins 非空:
  AllowOrigin = 列表精确匹配（含 scheme+host+port）
elif bind 为 loopback:
  使用现有 dev 谓词（localhost / 127.0.0.1 / tauri）
else:
  默认拒绝无列表的跨域（或仅同源）——迫使运维填 allowlist
```

预检：`Allow-Methods` 保持 GET/POST/DELETE/OPTIONS 等现有集合；`Allow-Headers` 须含 `Authorization`、`Content-Type`、`X-Melo-Client-Id`（为 multi-client 预留）。

## 2. 配置 / 数据

```toml
[daemon]
host = "127.0.0.1"
base_port = 38123
# 生产示例：
# host = "0.0.0.0"
# cors_origins = ["https://music.example.com", "http://192.168.1.10:5173"]

[auth]
enabled = true
# token via MELO_API_TOKEN
```

- Settings：`DaemonSettings.cors_origins: Vec<String>`（默认空）
- 不把 CORS 放到独立文件

## 3. 文档结构（`docs/deploy-remote.md`）

1. 威胁模型（局域网信任 vs 公网）  
2. 最小局域网步骤：改 host → 设 token → cors_origins 填手机/PC Web origin → 防火墙  
3. Caddyfile 示例：`reverse_proxy 127.0.0.1:38123` + 可选 `basicauth` **之外**仍建议 melo token  
4. 排障：401、CORS 红字、启动 `auth_required_for_non_loopback`  
5. 与 roadmap 链接  

## 4. 边界

| In | Out |
|---|---|
| bind 文档、cors 配置化、deploy 文档、启动日志字段 | mDNS、鉴权实现本体、多用户 |

## 5. 风险

| 风险 | 缓解 |
|---|---|
| 收紧 CORS 打破 Tauri/dev | loopback 保留 dev 谓词 |
| 用户只开 0.0.0.0 不开 auth | daemon-auth 硬拒 |
| 文档与代码漂移 | example 与 docs 同 PR；implement 验收勾选 |
| `Allow-Headers: Any` 过宽 | 生产 allowlist 模式可改为显式头列表 |
