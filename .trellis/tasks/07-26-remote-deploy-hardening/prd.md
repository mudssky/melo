# 远端部署绑定/CORS/TLS 文档与开关

## 状态
**planning · MVP-Remote · P0**

## 目标
生产可安全暴露：bind、CORS、反代 TLS 有配置与文档；开发体验不破坏。

## In scope
- 配置项：`server.bind`、`server.cors_origins`（或等价）
- 文档：局域网 / 公网（Caddy 反代示例）
- 与 auth 联动说明
- 默认值安全（默认 loopback 或需显式开启局域网）

## Out of scope
- 内置 ACME
- Cloudflare Tunnel 产品化（文档可提）

## 验收
- [ ] example 配置有注释
- [ ] docs 一页可跟做
- [ ] 错误 origin 被拒（若实现 CORS 中间件）
