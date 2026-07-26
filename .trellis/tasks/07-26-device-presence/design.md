# 设计：设备在线（Presence）

## 1. 方案决策

| 决策 | 选择 |
|---|---|
| 数据面 | 内存 `ClientPresenceRegistry`（与 ClientSession 可分可合；**推荐分**：presence ≠ queue） |
| 注册触发 | WS 连接成功后自动；HTTP 可 hello 补登记 |
| TTL | 60s；每次消息/heartbeat 刷新 |
| 展示 | 设置页「已连接设备」；只读一期 |
| kick | P2 可选；需 auth admin（guest 任务前等于有 token 即 admin） |

## 2. 数据 / API

```rust
struct ClientPresence {
  client_id: String,
  name: Option<String>,
  mode: Option<String>, // "local" | "remote"
  last_seen: Instant,
  holds_output_lock: bool, // 查询时读 output lock
  user_agent_short: Option<String>,
}
```

`GET /api/system/clients` → `Vec<ClientPresenceDto>`（时间用 `last_seen_age_ms`）。

`POST /api/system/clients/hello` body: `{ client_id, name?, mode? }`。

## 3. 与其它任务

- mutex：列表字段 `holds_output_lock`  
- multi-client：同一 `client_id`  
- auth：全需 Bearer  

## 4. 边界与风险

| 风险 | 缓解 |
|---|---|
| 冒充他人 client_id | 家庭信任模型；远期 token 绑定 client |
| 地图膨胀 | 上限 N=200，LRU |
| WS 风暴 | 复用已有 ping，不另造高频 HTTP |

## 5. 非目标

不做出席推送、不做「谁在听哪首歌」实时社交 feed（可后续）。
