# 移动 Web 布局与触控优化

## 状态
**planning · 体验 · P2**  
**依赖**：现有 AppShell / PlayerBar；不阻塞 auth

## 目标
在窄屏（≥390px 宽逻辑像素）完成浏览库、点歌、切歌、看队列；底栏与安全区可用；**零播放语义变更**。

## In scope
- 响应式：`AppShell` 侧栏→抽屉；主区可滚；`PlayerBar` 固定底  
- 触控热区 ≥44px（按钮/列表行点击区）  
- `env(safe-area-inset-*)` 垫底/顶  
- QueueSheet 全宽 sheet  
- devtools 390×844 手工或轻量截图清单  

## Out of scope
- 原生 App / 完整 PWA offline  
- 重做 design-system 色板（沿用现有）  
- 改 API  

## 验收
- [ ] 390 宽可点歌与切歌无横向严重溢出  
- [ ] 底栏不挡关键 CTA 或可滚及  
- [ ] 桌面布局不回归破坏（≥1024 仍双栏/侧栏）
