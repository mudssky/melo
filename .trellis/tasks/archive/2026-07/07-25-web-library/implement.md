# WebUI 媒体库 — 执行计划
1. 建 features/library 目录与路由
2. 写类型与 hooks
3. TrackRow + VirtualList + EmptyState
4. Search + debounce + 历史
5. 加入队列动作 + toast
6. 测试：列表渲染、空态、search 调用
## 验证
```bash
pnpm --filter web test
pnpm qa:ts
```
## 完成标准
- [ ] 三视图 + 搜索可用
- [ ] 1000 曲不卡
- [ ] 加入队列后 queue 反映
