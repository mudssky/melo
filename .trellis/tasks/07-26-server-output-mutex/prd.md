# 服务器出声控制权互斥

## 状态
**planning · MVP-Remote+ · P1**  
**依赖建议**：`multi-client-playback-session`（client_id 稳定）；`daemon-auth`

## 目标
**remote / 服务器扬声器** 同时仅一个 controller：避免多端同时 pause/next/seek 造成「抢遥控」。local 浏览器自播 **不受** 本锁阻塞。

## In scope
- 锁模型：`output_controller_client_id` + 可选 display name + `expires_at` 租约
- API：`acquire` / `release` / `heartbeat` / `steal`（配置 `player.output_allow_steal`）
- 全局出声操作（play/pause/next/prev/seek/volume 写）检查锁
- 无锁或锁属他人 → **409** + 稳定 code（如 `1423` `output_lock_held`）
- Web remote 模式：显示占用者；接管按钮（若允许 steal）
- 租约过期后可重新 acquire；持锁端断线靠 TTL 释放

## Out of scope
- 多房间多声卡路由
- local 域队列锁
- 音频矩阵/分组播放

## 验收
- [ ] A 持锁时 B 调 play → 409，A 仍控制
- [ ] release 或 TTL 后 B 可 acquire
- [ ] steal 在 allow_steal=true 时可测；false 时 403/409
- [ ] local 模式播放不要求持有 output lock
- [ ] 与出声表一致：仅 server 出声路径受锁

## 父契约
§4 服务器出声互斥：`output_controller_client_id` + 租约 + 接管。
