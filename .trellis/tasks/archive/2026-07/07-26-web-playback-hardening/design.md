# 设计：Web 播放状态机硬化

## 1. 状态机（local 默认）

```
Idle ──playNow──► LoadingSrc ──canplay/play──► Playing
Playing ──pause──► Paused
Playing ──playNow/skip──► LoadingSrc（换 src，保留 play intent）
* ──WS snapshot──► 应用 queue/current_song/modes；进度：local 忽略 position 回写（保护窗）
* ──disconnect──► 保留 last snapshot + 重连指数退避（已有 computeReconnectDelay）
```

## 2. 关键决策
| 问题 | 决策 |
|---|---|
| 进度权威 | local=HTMLAudio；remote=snapshot(+插值) |
| 命令后回跳 | `markLocalCommandGuard` 短窗（已有则审计时长） |
| 切歌 | 禁止 current_song effect 盲目 pause（已有注释，补测试锁住） |
| 出声切换 | 仅设置页；PlayerBar 不放 toggle |

## 3. 模块边界
- `playNow.ts`：insert+select+loadSong 编排
- `localAudio.ts`：单例 audio、intent、src
- `usePlaybackSync.ts`：WS/HTTP、命令封装
- `PlayerBar.tsx`：展示与绑定，不含业务分叉

## 4. 测试策略
- 单测 helpers：resolveQueuePlayMode、playNow 计划、reconnect delay
- mock fetch + mock Audio：命令序列
- 不测 CSS

## 5. 风险
Audio 在 jsdom 能力有限 → 用 mock controller 测编排，E2E 留给 smoke 任务。
