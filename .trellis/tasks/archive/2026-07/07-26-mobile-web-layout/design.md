# 设计：移动 Web 布局

## 1. 方案决策

| 决策 | 选择 |
|---|---|
| 断点 | `max-width: 768px` 为「移动壳」；390 为验收宽 |
| 导航 | 侧栏改 **抽屉**（汉堡）；桌面保持现侧栏 |
| 播放器 | 底栏 fixed；高度 CSS 变量 `--player-bar-height` 预留防 CLS |
| 队列 | bottom sheet 全宽，手势下滑关闭（若成本高则按钮关闭） |
| 语义 | **禁止**改 playNow/remote/local 逻辑 |

## 2. 结构

```
┌─────────────────────┐
│ header (menu+title) │
├─────────────────────┤
│ scroll main         │
│  library/playlist   │
├─────────────────────┤
│ PlayerBar + safe    │
└─────────────────────┘
```

## 3. CSS / a11y

- 热区：padding 扩大可点区域，视觉可仍小图标  
- `touch-action` 避免误滚与 seek 冲突（SeekBar 已有则审计）  
- 对比度不降  

## 4. 边界与风险

| 风险 | 缓解 |
|---|---|
| fixed bar 挡内容 | main `padding-bottom: calc(var(--player-bar-height) + safe)` |
| iOS 100vh | 用 `dvh` 或 `-webkit-fill-available` 文档化 |
| 桌面回归 | 既有 AppShell 测 + 手工 |

## 5. 非目标

不实现原生手势全局 pop；不改 daemon。
