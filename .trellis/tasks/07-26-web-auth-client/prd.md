# Web 客户端鉴权与凭证存储

## 状态
**planning · MVP-Remote · P0**  
**依赖**：`07-26-daemon-auth`

## 目标
Web 可配置并持久化 API token，所有 HTTP/WS 带凭证；401 时引导设置。

## In scope
- 设置页：token 输入/保存/清除（localStorage 键约定）
- `api/client` 注入 Authorization
- WS 连接带 token（与 daemon 方案对齐）
- 未授权 UI
- 测试 mock 401

## Out of scope
- 刷新令牌旋转
- SSO

## 验收
- [ ] 配置 token 后可访问受保护 API
- [ ] 错误 token 显示明确错误
- [ ] 不在日志/错误条打印完整 token
