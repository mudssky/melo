# 实施：只读分享链接

## 依赖

| 项 | 级别 |
|---|---|
| `daemon-auth` | 硬 |
| `guest-permission-tiers` | 强建议（复用 authz Capability） |
| 迁移工具 | 现有 DB migrator |

## 步骤

1. **迁移**  
   - 新表 `share_links`  
   - entity/repo

2. **Domain**  
   - `ShareService`：create（gen token+hash）、list、revoke、find_by_token、touch use_count  
   - 单测 hash 与过期

3. **Auth 集成**  
   - Bearer 先匹配长期 token，再匹配 share hash  
   - 注入 `Principal::Share { id, scope }`  
   - authz：写操作全拒；读按 scope 过滤（library handler 或 repo 层）

4. **API**  
   - `/api/shares` CRUD  
   - OpenAPI  

5. **Web admin**  
   - 创建/复制/撤销 UI（设置页）  

6. **Web 只读壳**  
   - 路由 `/share/:id`  
   - 精简 player + 列表  
   - fragment token 存储于 sessionStorage（非长期）

7. **测试**  
   - 过期、撤销、越权 playlist、scan 403、创建仅一次明文  

## 文件列表

| 路径 | 动作 |
|---|---|
| `migration` / `src/core/db/**` | 表 |
| `src/domain/share/**` | 新 |
| `src/daemon/auth.rs` / authz | 集成 |
| `src/api/shares.rs` | 新 |
| `src/api/library*.rs` | scope 过滤 |
| `apps/web/src/features/share/**` | 新 |
| `apps/web/src/app/routes.tsx` | 路由 |
| `apps/web/src/features/settings/**` | 管理入口 |
| 测试 | |

## 验证

```bash
cargo test -p melo -- share
# 手工：创建链 → 无痕窗口打开可播 → 过期/撤销后失败 → scan 403
```

## 完成定义

- [ ] 过期/撤销/写拒绝 可测  
- [ ] token 仅创建时明文；库中 hash  
- [ ] scope 越权 403  
- [ ] 只读 UI 无管理入口  
- [ ] relatedFiles 更新  

## 安全清单（PR 必勾）

- [ ] 日志无明文 token  
- [ ] 文档要求 HTTPS 公网分享  
