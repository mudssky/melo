# 实施：远端部署硬化

## 依赖

| 项 | 说明 |
|---|---|
| 协同 `daemon-auth` | 启动校验已存在或同波次；文档必须描述 |
| 可并行 | web-auth-client（文档提 token 来源） |
| 代码锚点 | `src/daemon/server.rs` `build_cors_layer`；`settings.rs` `DaemonSettings` |

## 步骤

1. **审计**  
   - 读现有 `build_cors_layer` 谓词与 `DaemonSettings`  
   - 列出 dev origin 白名单行为，写入 design 附录（PR 说明）

2. **配置**  
   - `cors_origins: Vec<String>` + serde default 空  
   - `config.example.toml` 注释三行场景：本机 / 局域网 / 反代后

3. **CORS 实现**  
   - 按 design 状态机改 `build_cors_layer(settings)`  
   - 允许头加入 `Authorization`、`X-Melo-Client-Id`  
   - 单测：列表匹配 / 拒绝；loopback 空列表走 dev 谓词

4. **启动可观测**  
   - serve 前 info 日志：`bind=... auth_enabled=... cors_mode=allowlist|dev_predicate|deny_cross_origin`  
   - **禁止**打印 token

5. **文档**  
   - 新建 `docs/deploy-remote.md`  
   - `docs/roadmap-remote-multi-device.md` 链到该页  
   - Caddy 最小示例（HTTP→HTTPS）

6. **交叉验收**  
   - 与 auth：文档排障表含「非 loopback 无 auth 起不来」

## 文件列表

| 路径 | 动作 |
|---|---|
| `src/core/config/settings.rs` | cors_origins |
| `src/daemon/server.rs` | build_cors_layer(settings) |
| `src/daemon/server` 测或新建 | CORS 单测 |
| `config.example.toml` | 注释 |
| `docs/deploy-remote.md` | 新 |
| `docs/roadmap-remote-multi-device.md` | 链接 |
| 启动路径 `cli/run.rs` 等 | 日志一行 |

## 验证

```bash
cargo test -p melo -- cors
# 手工：
# 1. host=127.0.0.1 默认：Vite dev 仍可调 API
# 2. host=0.0.0.0 + auth + cors_origins=[http://<phone-ip>:…]：手机浏览器可 fetch
# 3. 错误 Origin：预检失败
# 4. 按 docs/deploy-remote.md 走读一遍无死链
```

## 完成定义

- [ ] cors 可配置且生产不会反射任意 Origin  
- [ ] 文档一页可跟做 + Caddy 示例  
- [ ] 启动日志无 secret  
- [ ] 与 auth 硬规则交叉说明完整  
- [ ] relatedFiles 更新  

## 完成非目标

不做 ACME、不改播放语义、不实现 mDNS。
