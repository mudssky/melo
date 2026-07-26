# 实施：Daemon 鉴权

## 依赖

| 类型 | 项 |
|---|---|
| 前置 | 无代码硬依赖；父 `07-26-remote-multi-device` 契约已锁定 |
| 后置 | `07-26-web-auth-client`（硬依赖本任务 API/WS 约定） |
| 并行友好 | `remote-deploy-hardening` 后半可并行，但 bind 校验逻辑以本任务为准 |
| 外部 | iteration `api-contract-ci` 合并后跑 OpenAPI 门禁 |

## 步骤

1. **配置**  
   - 在 `src/core/config/settings.rs` 增加 `AuthSettings { enabled, token }` 与 `Settings.auth`  
   - `config.example.toml` / 默认：`enabled=false`，`token=""`  
   - 读取 `MELO_API_TOKEN`：非空则覆盖 token；实现注释写清是否强制 `enabled=true`（推荐是）  
   - 单元：默认值、env 覆盖、脱敏 Debug（`token` 不在 Debug 明文）

2. **错误码**  
   - `src/api/error.rs`：`ApiError::unauthorized()` → HTTP 401、`code=1401`、`msg=unauthorized`  
   - 保持 envelope：`{ code, msg, data }`

3. **中间件模块**  
   - 新建 `src/daemon/auth.rs`（或 `src/api/middleware/auth.rs`，二选一写进 relatedFiles）  
   - `auth_middleware`：enabled 短路；跳过 `OPTIONS`；解析 Bearer；常量时间比较  
   - 从 `AppState` 或 layer state 取 `AuthSettings`

4. **路由挂载**  
   - 改 `src/daemon/server.rs`：  
     - 匿名：`/api/system/health`  
     - 受保护 Router 套 auth layer  
   - 确认 stream（`/api/library/songs/{id}/stream`）在受保护侧  
   - CORS 仍用现有 `build_cors_layer`；本步不改 origin 策略（deploy 任务）

5. **启动 bind 校验**  
   - 在解析最终 `SocketAddr` 后、`serve` 前调用 `assert_auth_for_bind`  
   - 落点候选：`src/cli/run.rs` daemon 启动路径 + 任何 `next_bind_addr` / `daemon_bind_addr` 入口  
   - 单测表：loopback×disabled OK；`0.0.0.0`×disabled Err；`0.0.0.0`×enabled+token OK；enabled+空 token Err

6. **WebSocket**  
   - 定位现有 WS handler（`src/api` 或 `daemon` 事件路由）  
   - 实现：Upgrade 头 Bearer → query `token` → 首帧 auth 三选一（按 design 优先级）  
   - 失败 close；不把 token 写入事件日志

7. **OpenAPI**  
   - Security scheme HttpBearer；业务 path 标注  
   - 跑现有 openapi 生成/校验脚本（若有 `pnpm docs:api:check` / cargo 测试）

8. **CLI 最小对齐（建议同 PR 或明确 follow-up issue）**  
   - `src/cli/client.rs`：请求附加 `Authorization`（env `MELO_API_TOKEN`）  
   - 无此则文档写「CLI 在 auth 开启后须设 env」并在完成定义勾选「文档已写」

9. **测试**  
   - 集成：httptest 无/错/对 token  
   - 启动校验单测  
   - WS 鉴权测（若现有 WS 测框架可挂）

10. **验证命令与手工**  
    - 见下方「验证」

## 文件列表

| 路径 | 动作 |
|---|---|
| `src/core/config/settings.rs` | 增 AuthSettings |
| `config.example.toml`（或仓库等价 example） | 注释示例 |
| `src/daemon/auth.rs`（新） | 中间件 + bind 断言 |
| `src/daemon/mod.rs` | 导出 |
| `src/daemon/server.rs` | 挂 layer、拆匿名路由 |
| `src/api/error.rs` | unauthorized |
| `src/cli/run.rs` / `src/daemon/process.rs` | 启动前校验调用点 |
| WS 相关 handler 文件 | token 校验 |
| `src/cli/client.rs` | 可选带头 |
| `src/daemon/auth` 或 server 测 | 新测 |
| OpenAPI/`src/api/docs.rs` | security scheme |
| `docs/roadmap-remote-multi-device.md` 或 deploy 交叉链 | 一句指向 auth |

## 验证

```bash
# 单元/集成（鉴权相关）
cargo test -p melo -- auth
cargo test -p melo -- daemon

# 手工：loopback 无 auth
# curl -s http://127.0.0.1:38123/api/system/health

# 手工：启用 auth 后
# curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:38123/api/library/songs
# → 401
# curl -s -H "Authorization: Bearer $MELO_API_TOKEN" http://127.0.0.1:38123/api/library/songs
# → 200 envelope

# 启动失败：配置 host=0.0.0.0 且 auth.enabled=false → 非 0 退出且消息含 auth_required
```

（全仓 `pnpm qa` 非本规划任务必跑；实现阶段再跑。）

## 完成定义

- [ ] `auth.enabled=true` 时无/错 token → **401** + 稳定 code  
- [ ] 正确 Bearer → 业务 200  
- [ ] health 在 enabled 下仍可匿名  
- [ ] 非 loopback + 未启用/空 token → **拒绝启动**  
- [ ] WS 与 HTTP 同一 token 语义（三种通道按 design）  
- [ ] OpenAPI 含 security；token 不出现在日志断言（测或 code review 清单）  
- [ ] 下游 `web-auth-client` 可按本文对接，无歧义  
- [ ] relatedFiles 已回写 task.json  

## 回滚

- 配置 `enabled=false` + loopback 即回到今日行为；中间件短路无行为变化。
