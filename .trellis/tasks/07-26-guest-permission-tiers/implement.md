# 实施：权限分级

## 依赖

| 项 | 级别 |
|---|---|
| `daemon-auth` | **硬**（中间件扩展点） |
| `web-auth-client` | Web 藏按钮 |
| 后置 | `share-link-readonly` |

## 步骤

1. **配置模型**  
   - 扩展 `AuthSettings`：principals 或 admin_token + listener_token  
   - 兼容旧 `token` → admin  
   - example 注释

2. **Role 解析**  
   - `daemon/auth.rs`：校验 token 时返回 `Role`  
   - 插入 axum Extension

3. **授权表**  
   - `src/daemon/authz.rs`：`fn require(role, Capability)`  
   - 在 scan、organize、config 写、kick 等 handler 调用  
   - **清单 PR 列出每个保护点**

4. **me/bootstrap**  
   - 返回当前 role 供 Web

5. **Web**  
   - 读 role；Settings/Library 写入口 `disabled` 或 unmount  
   - 403 文案

6. **测试矩阵**  
   - listener×scan 403；listener×songs 200；admin×scan 200；无 token 401  

## 文件列表

| 路径 | 动作 |
|---|---|
| `src/core/config/settings.rs` | principals |
| `src/daemon/auth.rs` | role |
| `src/daemon/authz.rs` | 新 |
| `src/api/library.rs` 等写路由 | require admin |
| `src/api/system.rs` | me |
| `apps/web/src/api/*` | role |
| `apps/web` 设置/库写入口 | 藏 |
| 测试 | 矩阵 |
| OpenAPI | 403 响应 |

## 验证

```bash
cargo test -p melo -- authz
# curl 两组 token 对照 scan vs songs
pnpm --filter web test  # 角色 UI 若有测
```

## 完成定义

- [ ] 双角色配置可用且旧配置兼容  
- [ ] 服务端强制表，非仅 UI  
- [ ] 403/401 语义分离  
- [ ] 测试矩阵绿  
- [ ] relatedFiles 更新  

## 回滚

去掉 listener token 即全 admin；或 `authz_enabled=false` 短路（若加开关）。
