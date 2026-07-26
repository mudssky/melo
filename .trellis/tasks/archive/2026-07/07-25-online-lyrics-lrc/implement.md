# 在线歌词 LRC — 执行计划
1. LyricsProvider trait + lrclib 实现（feature flag）
2. LRC 解析 + 测试（边界/双语/偏移）
3. schema 迁移 + repository
4. API
5. 配置项 + 默认关
6. 测试
## 验证
```bash
cargo test --test lyrics_lrc
pnpm qa
```
