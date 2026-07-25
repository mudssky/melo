# WebUI 歌单队列 — 执行计划
1. playlist 列表 + 详情
2. CRUD + 确认弹窗
3. load to queue
4. QueueSheet + 拖拽
5. 测试：CRUD、危险确认、reorder
## 验证
```bash
pnpm --filter web test
pnpm qa:ts
```
## 完成
- [ ] Web 完成 load → queue 与 CLI 一致
- [ ] 删除有确认
