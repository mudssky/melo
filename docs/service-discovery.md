# Melo 局域网服务发现

> 与 `docs/deploy-remote.md`、`docs/roadmap-remote-multi-device.md`、任务 `07-26-service-discovery-mdns` 配套。  
> **发现 ≠ 免鉴权**：填对 base URL 后仍须配置 Bearer token（见 web-auth / deploy-remote）。

## 0. 结论（先读这个）

| 优先级 | 方案 | 何时用 |
|---|---|---|
| **一期（推荐、默认验收）** | **稳定主机名 / 固定 IP + 手填 base URL** | 所有平台；无额外依赖 |
| **二期（可选）** | daemon mDNS 广播（feature flag，**默认关**） | 需要零配置浏览服务列表时 |

**不要**把 mDNS 当成上线门闩。手机/PC 能用 `http://<hostname>:38123` 打开并完成 token 登录，即达成本任务体验目标。

## 1. 一期：主机名与固定地址（必做路径）

### 1.1 路由器 DHCP 主机名（首选）

1. 在路由器里给跑 daemon 的机器（如 mac mini / NAS）设 **DHCP 预约** + 主机名，例如：`melo-host` 或 `macmini`。  
2. 确认局域网内解析：

   ```bash
   # 任选其一
   ping melo-host
   # 或 dig / nslookup，视路由器 DNS 转发而定
   ```

3. Web 设置 → 连接 → Daemon 地址填写：

   ```text
   http://melo-host:38123
   ```

   端口以实际 `daemon.base_port` 为准（默认 **38123**，见 `config.example.toml`）。

4. **同时**填写 API Token（与 `MELO_API_TOKEN` / `auth.token` 一致）。  
   - 能打开 health **不等于**已授权业务 API。  
   - 无 token 访问受保护接口会 401。

### 1.2 固定局域网 IP

若路由器不支持自定义主机名：

1. 为服务器做 DHCP 静态绑定（如 `192.168.1.50`）。  
2. base URL：`http://192.168.1.50:38123`。  
3. 仍须 token。

### 1.3 反代域名（家庭 HTTPS）

公网或家庭 TLS 推荐 Caddy/Nginx 终结 HTTPS，daemon 仍听 `127.0.0.1`：

```text
https://music.lan
# 或
https://music.example.com
```

- Web `cors_origins` 填完整 Origin（含 scheme）。  
- 操作清单见 [`docs/deploy-remote.md`](./deploy-remote.md)。

### 1.4 示例组合

| 角色 | base URL 示例 | auth |
|---|---|---|
| 本机开发 | `http://127.0.0.1:38123` 或空（Vite 代理） | 可关 |
| 手机同 Wi‑Fi | `http://melo-host:38123` | **必开** |
| 反代 | `https://music.lan` | **必开**（token 进 Web 设置） |

## 2. `.local` / mDNS 主机名注意（即使不用 daemon 广播）

部分环境会用系统 mDNS 解析 `something.local`：

| 平台 | 注意 |
|---|---|
| macOS | 一般可用 Bonjour；浏览器访问 `http://name.local:38123` |
| Linux | 常需 Avahi；容器/无 systemd 的环境可能无解析 |
| Android | **私人 DNS / 严格模式** 可能导致 `.local` 失败 → 改用 DHCP 主机名或 IP |
| iOS | 同局域网通常可用；访客网络隔离时不可达 |
| Windows | 视版本与 Bonjour 服务；失败时回退 IP |

**排障顺序**：IP → 路由器主机名 → `.local` → 反代域名。  
**不要**在公网接口上依赖 mDNS。

## 3. 二期：daemon mDNS 广告（可选，默认关闭）

> 当前仓库 **默认不启用** 运行时 mDNS。下列为配置与实现约定，便于后续低成本落地；**无 flag 时 daemon 行为不变**。

### 3.1 配置草案（`config.example.toml` 已注释）

```toml
[daemon.discovery]
# 是否广播 mDNS（默认 false；公网/不可信网禁止打开）
mdns = false
# 展示名 / 实例名
service_name = "melo"
# 服务类型候选：_melo._tcp 或 _http._tcp
# service_type = "_melo._tcp"
```

### 3.2 实现约束（若编码）

| 项 | 约定 |
|---|---|
| 编译/运行 | 运行 flag 默认 `false`；可选 Cargo feature `mdns` 减依赖 |
| 库候选 | `mdns-sd` 等（选型时再钉版本） |
| 地址 | `0.0.0.0` 绑定时选主接口单播 IP；多网卡时 **文档仍以手填 baseUrl 为 SoT** |
| TXT | 允许 `ver`、`api=/api` 等；**禁止** token / 密码 |
| 鉴权 | 发现后连接仍 401，直至客户端配置 token |
| 生命周期 | 启动注册，优雅退出 unregister |
| 验证 | `dns-sd -B _melo._tcp`（macOS）或 Avahi 浏览 |

### 3.3 为何一期不做硬依赖

macOS / Windows / Linux 权限与沙箱差异大；强制 Avahi/Bonjour 会拖死 P2 合并。主机名方案零依赖、可跟做。

## 4. Web 客户端

1. 打开 **设置 → 连接**。  
2. 填 base URL（主机名或 IP + 端口）。  
3. 填 token → **测试连接** → **保存**。  
4. 页内「找不到服务器？」帮助摘要与本文一致；完整步骤以本文为准。

Agent/CLI 侧：`MELO_BASE_URL` 与 Web base URL 同一主机名即可。

## 5. 安全清单

- [ ] 非 loopback bind 已启用 auth + 非空 token  
- [ ] 发现/广告 TXT **无** secret  
- [ ] 公网不开启 mDNS  
- [ ] CORS allowlist 含手机实际 Origin（若跨域）  
- [ ] 不把真实 token 写进 git / 截图 / skill 示例  

## 6. 相关链接

- 远端部署与 CORS：[`docs/deploy-remote.md`](./deploy-remote.md)  
- 多设备路线图：[`docs/roadmap-remote-multi-device.md`](./roadmap-remote-multi-device.md)  
- 示例配置：`config.example.toml`  
- Agent 控制面：`.agents/skills/melo-control/SKILL.md`（播控语义；发现仍须正确 base URL）
