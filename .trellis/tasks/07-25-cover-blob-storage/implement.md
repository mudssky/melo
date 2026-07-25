# 封面 BLOB — 执行计划
1. 缓存目录 + 写入
2. 缩略图派生（webp）
3. schema 引用更新
4. artwork API + range
5. LRU + 配置上限
6. 测试
## 验证
```bash
cargo test --test artwork_cache
pnpm qa
```
