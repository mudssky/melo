# 每客户端播放会话（浏览器队列隔离）

## 状态
**planning · MVP-Remote+ · P1**  
**建议依赖**：`daemon-auth`（client 标识可信度）；iteration `web-playback-hardening`（local 状态机稳定）

## 目标
多浏览器 **local** 播放时，各自 queue / current / repeat / shuffle **互不覆盖**；**服务器全局队列**专供 remote 出声与「推到音箱」。默认主路径：共享曲库 + 各端自播。

## 问题陈述
今日 `PlayerService` + `PlayerSessionStore` 是**全局一份**。两端同时 `playNow`/select 会互相踩队列与当前曲，破坏「各听各的」。

## In scope
- Web：`client_id` UUID，`localStorage['melo.clientId']`，请求头 `X-Melo-Client-Id`
- 服务端：`ClientPlaybackSession` 存储（一期**内存** + TTL 淘汰）
- 分流：带 client 头且 **local 意图** 的 queue/select/skip → client 域  
- 全局域：现有 `/api/queue/*`、`/api/player/*` 出声控制在 **无 client 隔离意图** 或 remote 模式下仍写 `PlayerService`
- 兼容：无 `X-Melo-Client-Id` → **今日全局行为**（文档标 multi-device 下 deprecated）
- 双 client 集成测

## Out of scope
- 多设备实时同步同一私人队列
- 替换或删除全局 `session_store`（remote 仍用）
- 改 mpv 多实例
- 权限角色

## 验收
- [ ] 两浏览器 local 同时 playNow，互不影响对方当前曲与队列顺序
- [ ] remote 全局队列/出声仍可用且不被 local 客户端静默改写（除非显式「推到服务器队列」——若本期不做推送，则 local 路径**零写入** PlayerService 队列）
- [ ] 无 client 头行为与改前一致（回归）
- [ ] 出声表：local 路径 skip/select **默认不出声**（与现有 skip_next/select_index 一致）

## 与父契约
- 双播放域表：Server output vs Client local  
- `client_id` 头名固定
