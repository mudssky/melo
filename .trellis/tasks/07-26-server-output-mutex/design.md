# 设计：出声互斥

## 锁
`OutputLock { client_id, name?, expires_at }`  
心跳：WS ping 或 `POST /api/player/output/heartbeat`

## 策略
- `acquire` / `release` / `steal`（配置是否允许 steal）
- 全局 play/next/prev/pause 检查锁

## UI
PlayerBar remote：显示「控制中/只读」。
