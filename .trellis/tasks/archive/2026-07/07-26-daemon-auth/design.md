# 设计：Daemon 鉴权

> 父契约：`07-26-remote-multi-device/design.md` §2 信任边界与鉴权。  
> 关联：`web-auth-client` 消费本任务约定；`remote-deploy-hardening` 消费 bind 硬规则。

## 1. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 一期机制 | **静态 Bearer token** | 家庭/局域网够用；无 OIDC 依赖 |
| 配置源 | `auth.enabled` + `auth.token`；env `MELO_API_TOKEN` 覆盖 token | 部署可注入密钥，不进仓库 |
| 比较 | 常量时间（`subtle`/`constant_time_eq`） | 防时序侧信道 |
| 失败语义 | HTTP **401** + envelope `code` 稳定（建议 `1401`，`msg=unauthorized`） | 与现有 `ApiError` 一致 |
| Health | `GET /api/system/health` **匿名** | 反代/探活；不泄曲库 |
| 其余 API | enabled 时一律鉴权（含 stream、OpenAPI 业务路由） | 默认安全 |
| Docs/Swagger | 跟 `daemon.docs`：`local` 仅 loopback 可匿名看 docs；`network` 亦需 token 或仅 loopback | 防 schema 暴露管理面 |
| 非 loopback | **硬拒启动**若 `auth.enabled=false` 或 token 空 | 对齐 Hermes `INSECURE_NO_AUTH` 教训 |
| 二期 | 密码换短期 token；本任务只留配置扩展位 | 不阻塞 MVP-Remote |

**明确不做（本任务）**：OAuth、多用户密码库、mTLS、per-route 角色（→ `guest-permission-tiers`）。

## 2. 配置模型

```toml
[auth]
enabled = false          # 默认关：仅适合 loopback 开发
token = ""               # 或由 MELO_API_TOKEN 注入；勿提交真实值
# 预留：# password_hash = ""  # 二期
```

- `Settings` 增加 `AuthSettings { enabled: bool, token: String }`
- 加载后：若 env `MELO_API_TOKEN` 非空 → 覆盖 `token` 且可暗示 enabled（实现选：仅覆盖 token，enabled 仍由配置；**推荐** env 有值时 `enabled=true`，写进 design 实现注释）
- **日志红线**：token 永不进 trace/access log；错误响应不回显期望 token

## 3. 中间件（HTTP）

### 3.1 位置

- 新模块：`src/daemon/auth.rs`（或 `src/api/auth_layer.rs`）
- 在 `src/daemon/server.rs` 组装路由时：
  1. 拆出 **匿名路由**：`/api/system/health`（及可选 `GET /` 若存在探活）
  2. **受保护路由**：其余 `/api/**`、stream、WS upgrade
  3. `axum::middleware::from_fn_with_state` 挂在受保护 Router 上
- 顺序建议：`TraceLayer` → `CorsLayer` → **Auth layer** → handlers  
  （CORS preflight `OPTIONS`：无 Authorization 时须放行 OPTIONS，否则浏览器预检失败）

### 3.2 算法

```
if !auth.enabled:
  next()
extract Authorization: Bearer <t>  （缺头 / 非 Bearer → 401）
constant_time_eq(t, configured_token)  （空配置 token 且 enabled → 启动期已失败；运行期仍 401）
ok → next()
```

- 不区分「token 错」与「无 token」（统一 unauthorized）
- 与 `ApiError` 对齐：`status=401, code=1401, msg=unauthorized`

### 3.3 测试夹具

- `AppState::for_test` / 集成测：可注入 `AuthSettings`
- 用例：enabled+无头→401；错 token→401；对 token→200；disabled→200 无头

## 4. WebSocket 鉴权（全仓统一一种）

**选定方案（一期）**：连接 URL query `?token=<bearer>` **或** 首帧 JSON  
`{"type":"auth","token":"..."}` 在 upgrade 后 3s 内必须成功，否则关连接。

| 通道 | 优先级 |
|---|---|
| HTTP Upgrade 请求头 `Authorization: Bearer` | 1（CLI/原生） |
| Query `token=` | 2（浏览器 WebSocket 难设自定义头） |
| 首帧 auth | 3（若 1/2 皆无则要求首帧） |

- 浏览器生产路径：**仅 TLS 或可信局域网**下允许 query token；文档警告代理 access log 可能记 query
- WS 失败：关连接；可选先发 `{"type":"error","code":1401}` 再 close(4401)
- **禁止**第二套并行语义；`apps/web` 与 CLI 跟同一文档

## 5. 启动 bind 校验（硬规则）

在 **真正 `TcpListener::bind` 之前**（`cli/run.rs` / `daemon/process` 解析出最终 `SocketAddr` 后）：

```
fn assert_auth_for_bind(addr: SocketAddr, auth: &AuthSettings) -> MeloResult<()> {
  let loopback = addr.ip().is_loopback();
  if !loopback {
    if !auth.enabled || auth.token.trim().is_empty() {
      return Err(MeloError::Message(
        "auth_required_for_non_loopback_bind: set auth.enabled=true and auth.token / MELO_API_TOKEN"
      ));
    }
  }
  Ok(())
}
```

| bind IP | auth.enabled | token | 结果 |
|---|---|---|---|
| 127.0.0.1 / ::1 | false | 空 | **允许**（本地开发） |
| 127.0.0.1 | true | 非空 | 允许 |
| 0.0.0.0 / 局域网 IP | false | * | **启动失败** |
| 0.0.0.0 | true | 空 | **启动失败** |
| 0.0.0.0 | true | 非空 | 允许 |

- `MELO_BASE_URL` 解析出的 host 同样走该校验
- 失败信息必须可操作（指向配置键），exit non-zero
- **不做**「仅警告继续跑」——父 design 硬规则

## 6. OpenAPI

- `utoipa` Security scheme：`HttpBearer`
- 受保护 path 标注 security；health 不标注
- 与 iteration `api-contract-ci` / `docs:api:check` 同步

## 7. 数据 / 状态

- **无新表**（静态 token）
- 运行态：`AppState` 持有 `AuthSettings` 只读副本（或 `Arc`）

## 8. 边界

| In | Out |
|---|---|
| HTTP/WS Bearer、启动校验、health 豁免、OpenAPI scheme、集成测 | 角色分级、分享链、密码登录 UI、CORS/TLS 正文（deploy 任务） |

## 9. 风险

| 风险 | 缓解 |
|---|---|
| 破坏无鉴权本地 dev | 默认 `enabled=false` + loopback 默认 host |
| Query token 进代理日志 | 文档强调 TLS/反代 strip；优先 Authorization |
| OPTIONS 被鉴权挡死 | 中间件跳过 OPTIONS |
| CLI 未带头突然 401 | 同步 `src/cli/client.rs` 读 env token（本任务或 follow 注明；**本任务至少**文档 + 测试替身） |
| token 进错误页 | Web 任务负责；daemon 响应永不回显 token |

## 10. 与出声表 / 三树

- 鉴权 **不改变** skip/select 出声语义
- 仅守护 API 门；SQLite 仍单 daemon 写
