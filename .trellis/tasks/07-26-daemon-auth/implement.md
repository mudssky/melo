# 实施：Daemon 鉴权

## 步骤
1. Settings + example config + env
2. Auth layer + 路由挂载
3. WS 握手/首包校验
4. 启动校验 bind vs auth
5. 测试 + openapi security
6. `pnpm qa` / cargo test

## 文件
- `src/core/config/settings.rs`
- `src/daemon/server.rs` / 新 `src/daemon/auth.rs`
- `config.example.toml`
- `src/api/docs.rs`
