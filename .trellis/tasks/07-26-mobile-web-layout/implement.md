# 实施：移动 Web 布局

## 依赖

无硬依赖远端 auth；建议在 Web 主路径稳定后做。可与 stream-resilience 并行。

## 步骤

1. **审计**  
   - `AppShell.tsx`、`PlayerBar.tsx`、`QueueSheet.tsx`、相关 CSS module  
   - 列出溢出与 <44px 控件清单

2. **Shell 响应式**  
   - 移动抽屉导航；focus trap 简单版  
   - main 底部 padding

3. **PlayerBar / Queue**  
   - safe-area；按钮热区  
   - QueueSheet 全宽

4. **列表行**  
   - `TrackRow` 点击区增高

5. **验收**  
   - Chrome devtools 390；可选真机  
   - 既有 `AppShell.test.tsx` 不红

6. **文档**  
   - 无强制；可在 roadmap 勾体验

## 文件列表

| 路径 | 动作 |
|---|---|
| `apps/web/src/app/AppShell.tsx` | 抽屉 |
| `apps/web/src/app/AppShell` CSS | |
| `apps/web/src/features/player/PlayerBar.tsx` | |
| `apps/web/src/features/player/QueueSheet.tsx` | |
| `apps/web/src/features/player/Controls.tsx` / SeekBar | 热区 |
| `apps/web/src/components/TrackRow.tsx` | |
| `apps/web/src/styles/**` | token/safe |
| 测试 | 布局 smoke 可选 |

## 验证

```bash
pnpm --filter web test -- AppShell
# 手工：devtools iPhone 12/390 宽走完 搜歌→点播→切歌→队列
```

## 完成定义

- [ ] 390 主路径可用  
- [ ] 桌面无严重回归  
- [ ] 不改播放 API/状态机  
- [ ] relatedFiles 更新  
