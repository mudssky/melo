# 实施：移动 Web 布局

## 步骤
1. [x] 审计 AppShell / PlayerBar / QueueSheet / TrackRow
2. [x] Shell：≤768 汉堡抽屉导航；Escape/backdrop 关闭
3. [x] PlayerBar：safe-area-inset-bottom；QueueSheet 全宽 sheet；热区 44
4. [x] TrackRow iconBtn 44；DetailDrawer bottom 含 safe
5. [x] tokens `--touch-target-min`；dvh；AppShell 测抽屉
6. [ ] 手工 390（可选）

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/app/AppShell.test.tsx
# 5 passed
pnpm --filter @melo/web typecheck
```

## 完成定义
- [x] 窄屏抽屉可导航
- [x] 底栏 safe-area；队列全宽
- [x] 触控热区 token 44
- [x] 不改播放语义/API
- [x] 桌面侧栏保留；测试绿
