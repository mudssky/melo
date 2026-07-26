# 每客户端播放会话（浏览器队列隔离）

## 状态
**planning · MVP-Remote+ · P1**  
**建议依赖**：daemon-auth（标识 client）；web-playback-hardening

## 目标
多浏览器 local 播放时，各自 queue/current 互不覆盖；服务器全局队列保留给 remote 出声。

## In scope
- `client_id` 生成与传递
- 服务端 per-client 会话存储（内存 + 可选 SQLite 表）
- API：client 作用域的 queue 操作或头驱动路由
- Web playNow/skip 走 client 会话
- 兼容：无 client 头 = 旧全局行为

## Out of scope
- 多设备同步同一私人队列（可选后期）
- 替换全局 session_store 语义

## 验收
- [ ] 两浏览器同时 playNow 互不影响对方当前曲
- [ ] remote 全局队列仍可用
- [ ] 测试双 client
