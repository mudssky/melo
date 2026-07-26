# WebUI 播放器壳 — 执行计划
1. Zustand store + WS hook（自动重连）
2. PlayerBar 布局 + 全部控件
3. Seek 拖拽（预览 + commit）
4. 封面/动画 + reduced-motion
5. QueueSheet 展开（依赖 playlist-queue 的 QueueSheet 组件，可拆共享）
6. 快捷键 Space（焦点非 input 时）
7. 测试：渲染、aria-label 切换、seek 调用、断连降级
## 验证
```bash
pnpm --filter web test
pnpm qa:ts
# 手动：daemon 播着，开 web 看 PlayerBar 跟随
```
## 完成
- [ ] play/pause/next/prev/seek/volume 都映射 daemon
- [ ] WS 断后 3s 内降级轮询
- [ ] a11y 键盘可用
