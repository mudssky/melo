# Wasm 插件 — 执行计划
1. 选 crate（wasmtime）
2. 清单 + 加载器
3. host ABI 最小集（先 metadata hook）
4. 示例插件
5. 崩溃隔离 + fuel
6. 测试
## 验证
```bash
cargo test -p melo-plugins
```
## 备注
**Phase 3**，可与 Web 解耦推进。
