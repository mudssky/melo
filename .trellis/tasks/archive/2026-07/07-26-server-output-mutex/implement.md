# 实施：服务器出声互斥

## 依赖

| 项 | 说明 |
|---|---|
| `multi-client-playback-session` | client_id 头；域分流已存在更佳 |
| `daemon-auth` | API 需登录 |
| 并行 | `device-presence` 可展示 holder |

## 步骤

1. **Lock 状态**  
   - `src/domain/player/output_lock.rs` 或并入 `PlayerService`  
   - acquire/release/heartbeat/steal/status + 单测时间注入（可 `Instant` mock）

2. **配置**  
   - `settings` player 段 TTL、allow_steal

3. **API 路由**  
   - `src/api/player.rs` 增 output_* handlers  
   - OpenAPI 路径

4. **包装出声写操作**  
   - 对 server 域 play/pause/next/... 调 `ensure_controller`  
   - **跳过** select/skip（不出声）与 client 域

5. **Web**  
   - remote 自动 acquire + heartbeat hook  
   - PlayerBar / Controls 只读态  
   - i18n

6. **测试**  
   - 双 client 抢 lock  
   - TTL 过期  
   - local 不检查

## 文件列表

| 路径 | 动作 |
|---|---|
| `src/domain/player/output_lock.rs` | 新 |
| `src/domain/player/service.rs` 或 app | 集成 |
| `src/core/config/settings.rs` | TTL 配置 |
| `src/api/player.rs` | 路由 + ensure |
| `apps/web/src/api/player.ts` | client |
| `apps/web/src/features/player/*` | UI |
| `apps/web/src/stores/playbackStore.ts` | remote 生命周期 |
| 测试文件 | |

## 验证

```bash
cargo test -p melo -- output_lock
# 手工两浏览器 remote：
# A 控制播放；B play → 409 与提示
# A 关页等 TTL；B 可接管
```

## 完成定义

- [x] 互斥 API 与 409 稳定 code  
- [x] 出声写路径全覆盖（play/pause/toggle/stop/next/prev/seek/volume/mute/unmute + queue/play）  
- [x] local 不受影响  
- [x] 租约/steal 可测  
- [ ] Web remote acquire/heartbeat UI（本 worker 范围 defer）  
- [x] relatedFiles 更新  

## 回滚

配置 `output_lock_ttl_secs=0` 表示禁用锁（若实现）；或 revert。
