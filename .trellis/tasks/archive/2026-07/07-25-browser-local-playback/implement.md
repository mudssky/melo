# 浏览器本地播放 — 执行计划
1. 后端 stream handler + range
2. 安全测试
3. PlayerBar 增加 mode 切换
4. 前端 audio 元素与 store 对齐
5. 测试：浏览器出声、daemon 可不播
## 验证
```bash
cargo test --test stream_api
pnpm --filter web test
```
## 备注
**后置于 WebUI MVP**；可在 web-player-shell 之后做。
