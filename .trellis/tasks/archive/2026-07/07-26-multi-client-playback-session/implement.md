# 实施：多客户端播放会话

## 依赖

| 依赖 | 级别 |
|---|---|
| `07-26-daemon-auth` | 建议：识别可信客户端；无 auth 亦可先做头隔离（局域网） |
| iteration `web-playback-hardening` | 建议：local 状态机稳定后再切分流 |
| **后置** `server-output-mutex` | mutex 只护全局出声，本任务先划清域 |
| 父契约 | client_id 头、双域表 |

## 步骤

1. **Domain Registry**  
   - 新文件如 `src/domain/player/client_session.rs`  
   - `ClientSessionRegistry`：get_or_create、mutate queue、snapshot、reap  
   - 单测：两 client 互不干扰；TTL

2. **挂载 AppState**  
   - `src/daemon/app.rs`：`Arc<ClientSessionRegistry>`  
   - 不替换现有 `player: Arc<PlayerService>`

3. **Scope 解析**  
   - 小工具 `playback_scope.rs`：读 `X-Melo-Client-Id` + `X-Melo-Playback-Target`  
   - 规则按 design；单测表驱动

4. **API 分流**  
   - 改 `src/api/queue.rs`、`src/api/player.rs` 中 select/skip/queue 突变：  
     - `Scope::Client` → registry  
     - `Scope::Server` → `state.player`  
   - **Client 域拒绝** `play`/`pause`/出声 next（返回 409 `code` 稳定，如 `1409` `msg=client_scope_no_server_output`）  
   - GET 类 snapshot 按 scope

5. **OpenAPI**  
   - 头参数文档化；security 仍跟 auth

6. **Web**  
   - `melo.clientId` 生成  
   - `client.ts` 附加头  
   - `playNow.ts` / queue API / playbackStore：local⇒client，remote⇒server  
   - QueueSheet 数据源不串域

7. **WS（若有 queue 推送）**  
   - 事件带 `scope` + `client_id`；端上过滤

8. **测试**  
   - 集成：client A/B 各 add+select，断言队列  
   - 回归：无头时全局行为  
   - 断言 local 路径不调用 backend play（mock backend）

9. **文档**  
   - 父 design 已有；本任务 PR 链 `docs/roadmap-remote-multi-device.md` 一句「已实现 per-client」

## 文件列表

| 路径 | 动作 |
|---|---|
| `src/domain/player/client_session.rs` | 新 |
| `src/domain/player/mod.rs` | 导出 |
| `src/daemon/app.rs` | 持有 registry |
| `src/api/queue.rs` | 分流 |
| `src/api/player.rs` | select/skip/play 边界 |
| `src/api/playback_scope.rs`（可选） | 解析 |
| 对应 `*/tests.rs` | |
| `apps/web/src/api/client.ts` | 头 |
| `apps/web/src/api/queue.ts` / `player.ts` | target |
| `apps/web/src/features/player/playNow.ts` | |
| `apps/web/src/stores/playbackStore.ts` | |
| OpenAPI | 头 |

## 验证

```bash
cargo test -p melo -- client_session
cargo test -p melo -- queue
# 手工双浏览器：
# 1. 两窗 local，各点不同歌 → 各自当前曲不同
# 2. 一窗 remote 改全局队列 → 另一窗 local 队列不变
# 3. 无头的 curl 队列 API 仍改全局（兼容）
```

## 完成定义

- [x] 双 client 隔离可测且绿  
- [x] **全局 queue 边界**写进测试：client 操作不改变 `PlayerService` 队列  
- [x] local skip/select 不出声  
- [x] legacy 无头行为保持  
- [ ] Web 自动带 client_id（本任务 worker 范围 defer 至 web 批次）  
- [x] relatedFiles 更新  

## 回滚

Feature 开关（可选）`player.client_sessions_enabled`：false 时忽略 client 头，全走全局——若实现成本低可做；否则文档回滚即 git revert。
