# 实施：设备在线

## 依赖

| 项 | 说明 |
|---|---|
| `daemon-auth` | GET clients 需鉴权 |
| `multi-client` / mutex | 复用 client_id、lock 状态（软） |
| 并行 | 可与 mutex 同波 |

## 步骤

1. `ClientPresenceRegistry` 模块 + reap 任务  
2. WS 连接/断开钩子登记与刷新  
3. HTTP hello + GET list  
4. OpenAPI  
5. Web 设置页列表组件（轮询 10s 或 WS 通知）  
6. 测试：双 hello、过期、401  

## 文件列表

| 路径 | 动作 |
|---|---|
| `src/domain/player/presence.rs` 或 `src/daemon/presence.rs` | 新 |
| `src/daemon/app.rs` | 持有 |
| `src/api/system.rs` | 路由 |
| WS handler | 钩子 |
| `apps/web/src/features/settings/*` | UI |
| `apps/web/src/api/system.ts` | client |
| 测试 | |

## 验证

```bash
cargo test -p melo -- presence
# 两浏览器打开 → 设置页两条；关一窗等 TTL → 一条
```

## 完成定义

- [x] 列表 API 正确且需 auth
- [x] TTL 淘汰可测
- [ ] UI 可见（Web 设置页 defer）
- [x] 无 secret 泄漏
- [x] relatedFiles 更新
