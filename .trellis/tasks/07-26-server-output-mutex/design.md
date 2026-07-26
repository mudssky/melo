# 设计：服务器出声互斥

## 1. 方案决策

| 决策 | 选择 |
|---|---|
| 锁粒度 | 整份 **全局 PlayerService 出声控制**（非单曲） |
| 持有者 | `client_id`（与 multi-client 同头）；可附 `controller_name` |
| 租约 | 默认 30s；heartbeat 续期；过期视为空闲 |
| 抢权 | `steal` 显式 API；配置 `output_allow_steal` 默认 **true**（家庭场景）或 false（严）——**推荐默认 true + UI 确认** |
| 读路径 | GET snapshot **不**要求锁 |
| local | **不**检查本锁 |

## 2. 数据

```rust
struct OutputLock {
  client_id: String,
  name: Option<String>,
  expires_at: Instant,
}
// AppState 或 PlayerService 内 Mutex<Option<OutputLock>>
```

配置：

```toml
[player]
output_lock_ttl_secs = 30
output_allow_steal = true
```

## 3. API

| Method | Path | 语义 |
|---|---|---|
| POST | `/api/player/output/acquire` | body 可选 `{name}`；已是自己则续租；他人未过期 → 409 |
| POST | `/api/player/output/release` | 仅持有者 |
| POST | `/api/player/output/heartbeat` | 持有者续租 |
| POST | `/api/player/output/steal` | allow_steal 时强制接管 |
| GET | `/api/player/output/status` | `{holder, expires_in_ms, allow_steal}` |

受保护操作包装：`play/pause/toggle/stop/next/prev/seek/volume/mute/...` 在 **server 域** 调用前 `ensure_output_controller(client_id)`。

错误：`ApiError { status:409, code:1423, msg:output_lock_held }`，`data` 可含 holder 短信息（非 token）。

## 4. Web UX

- remote 模式进入时自动 `acquire`（失败则只读 UI）  
- PlayerBar：徽章「控制中 / 他人控制中：{name}」  
- 心跳：与 progress/WS 同频或 10s interval  
- 切回 local：可选 release（推荐 release，避免占锁）

## 5. 边界与风险

| 风险 | 缓解 |
|---|---|
| 忘记 heartbeat 掉锁 | TTL 明确；UI 倒计时可选 |
| 与 client 域混淆 | ensure 只包 server 出声 |
| 无 client_id 的 legacy | 视为 `legacy` 匿名控制器或 **不兼容 multi-device 时跳过锁**（配置 `output_lock_require_client_id`）——推荐：无 id 时允许但日志 warn（单机 TUI/CLI） |

## 6. 非目标

不锁库扫描、不锁 playlist CRUD（那是 guest 角色任务）。
