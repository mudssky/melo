# 设计：Daemon 鉴权

## 方案
静态 **Bearer token**（一期）。配置与 env 覆盖；token 不进日志。

## 中间件位置
Axum layer 包业务路由；docs/openapi 可同策略或仅本机。

## Health
`GET /api/system/health` **匿名**（探活/反代）；`status` 与业务 API **需鉴权**。

## 绑定策略
- `bind=127.0.0.1`：允许 auth.enabled=false（本地开发）
- `bind=0.0.0.0` 或非 loopback：必须 enabled 且 token 非空，否则拒绝启动

## WS
优先：`Authorization` 头（浏览器 WS 难设时）或 `?token=`（注意日志泄漏）→ 推荐 **首条 message auth** 或 subprotocol；子任务实现选一种并文档化。浏览器可用：连接 URL query token（仅 TLS 下）。

## 安全
常量时间比较；失败不区分「无用户」。
