# CLI/WS 事件 watch

## 状态
**planning · Wave A2 · P2**

## 目标
提供机器可读事件流，Agent 订阅 Library/Playlist（及必要 Player）变更，避免轮询拼真相。

## In scope
- `melo watch --events <kinds>` 或 `melo events watch`
- 连接现有 WS；stdout **NDJSON** 一行一事件
- 过滤 kind；断开/重连策略最小可用
- 文档：与 Web ws-client 同源事件，不另造 event 类型

## Out of scope
- 完整多路复用管理 UI
- 替换现有 player snapshot WS 协议

## 依赖
- A0（错误/退出）；事件总线已有
- 可与 Web `ws-client-library-refresh` 并行

## 验收
- [ ] 触发库变更可在 watch 输出见到对应事件 JSON 行
- [ ] 无效 kind / daemon down 行为符合 A0
- [ ] skill 可引用替代 sleep 轮询
