# WS 广播 — 执行计划
1. 定义事件 enum + payload
2. service hook 发送
3. axum ws handler
4. TUI 订阅（可选，软依赖）
5. Web hook 订阅（在 web-library/playlist-queue 里消费）
6. 测试：一端改歌单另一端收到；播放 WS 回归
## 验证
```bash
cargo test --test ws_broadcast
pnpm qa
```
