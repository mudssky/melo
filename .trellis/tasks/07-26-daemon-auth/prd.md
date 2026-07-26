# Daemon API 鉴权（Token/密码）

## 状态
**planning · MVP-Remote · P0**

## 目标
为 HTTP 与 WebSocket 提供强制/可配置鉴权，使非 loopback 暴露时不可匿名访问。

## In scope
- 配置：`auth.enabled`、`auth.token`（或 env `MELO_API_TOKEN`）
- 中间件：校验 Bearer；健康检查是否豁免（design 定：`/health` 可匿名或同样保护——**推荐 health 可匿名、其余保护**）
- WS 鉴权与 HTTP 一致语义
- 错误：401 + 稳定 code
- 测试：有/无 token；loopback 策略
- OpenAPI 安全 scheme

## Out of scope
- OAuth/OIDC
- 多用户密码库（见 guest-permission-tiers）
- mTLS

## 验收
- [ ] enabled 时无 token → 401
- [ ] 正确 token → 200
- [ ] 非 loopback + enabled=false 启动失败或强警告（design 选硬拒）
- [ ] 集成测试
