# Daemon API 鉴权（Token/密码）

## 状态
**planning · MVP-Remote · P0**  
**父任务**：`07-26-remote-multi-device`  
**后置硬依赖方**：`07-26-web-auth-client`

## 目标
为 HTTP 与 WebSocket 提供强制/可配置鉴权，使非 loopback 暴露时不可匿名访问；与父契约一致：**非 loopback 绑定必须启用鉴权**。

## 背景
远端多设备默认共享曲库 + 浏览器自播，daemon API 一旦绑 `0.0.0.0` 即暴露库与控制面。一期用静态 Bearer，不做 OIDC。

## In scope
- 配置：`auth.enabled`、`auth.token`；env `MELO_API_TOKEN`
- 中间件：Bearer 校验；`GET /api/system/health` **匿名**；其余业务 API/stream 保护
- **启动 bind 校验**：非 loopback 且未启用/空 token → **拒绝启动**（硬拒，非仅警告）
- WS 与 HTTP 同一 token 语义（头 / query / 首帧，design 定优先级）
- 错误：HTTP 401 + 稳定 envelope code（`1401`）
- OpenAPI security scheme
- 集成测：有/无/错 token；bind 矩阵

## Out of scope
- OAuth/OIDC、mTLS
- 多用户密码库 / 角色（→ `guest-permission-tiers`）
- CORS/TLS 正文（→ `remote-deploy-hardening`）
- 改出声 skip/select 语义

## 验收
- [ ] enabled 时无 token → 401
- [ ] 正确 token → 200
- [ ] health 在 enabled 下仍可匿名
- [ ] 非 loopback + enabled=false 或空 token → **启动失败**
- [ ] WS 拒绝无凭证连接（按 design 通道）
- [ ] 集成测试 + OpenAPI scheme

## 参考
- 父 design §1–2  
- `docs/roadmap-remote-multi-device.md`
