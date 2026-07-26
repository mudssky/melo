# TUI 封面 — 执行计划
1. 检测终端图形能力
2. 拉缩略图 + 缓存
3. 渲染组件接入现有 layout
4. 降级路径
5. 测试（mock 终端）
## 验证
```bash
cargo test --test tui_cover
pnpm qa
```
