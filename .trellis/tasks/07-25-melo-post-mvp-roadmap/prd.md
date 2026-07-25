# Melo 后MVP能力路线图

## 状态
**planning** — 仅规划占位，**不阻塞 MVP**。实现须单独 `task.py start` 并补齐 design/implement。

创建日期：2026-07-25

## 背景

一期（MVP）目标见 `docs/superpowers/specs/2026-04-09-melo-design.md`：
`library + playlist + organize + playback + TUI` 闭环。

一期 **§14.2 明确不做** 与「后续能力」在 MVP 中刻意延后；本父任务把它们收成可追踪的 post-MVP 任务树，避免遗忘。

历史实现计划：`docs/superpowers/plans/2026-04-09-melo-phase-1.md`（任务勾选有历史偏差；以代码与已归档 Trellis 任务为准）。

## MVP 已收敛（不在本父任务实现）

已归档 superpowers 迁移 + 一期缺口（library/playlist/control/tui/help-i18n 等）。本路线图 **不重复** 这些能力。

## 任务地图（12 子任务）

| 子任务 | 来源 | 建议优先级 | 说明 |
|---|---|---|---|
| `07-25-web-frontend` | §14.2 / §2 web | P2 | 浏览器遥控 UI，对接 daemon |
| `07-25-browser-local-playback` | §14.2 / §2 双输出 | P2 | 浏览器内解码播放（非仅遥控本机 mpv） |
| `07-25-queue-persistence` | §14.2 | P1 | queue/会话持久化恢复 |
| `07-25-online-lyrics-lrc` | §14.2 / 歌词章 | P2 | 在线抓取 + LRC 时间轴入库 |
| `07-25-auto-tag-musicbrainz` | §14.2 / 定位 | P3 | auto-tag / MusicBrainz |
| `07-25-beets-query-compat` | §14.2 | P3 | beets 查询语法完整兼容 |
| `07-25-beets-template-compat` | §14.2 | P3 | beets 模板语法完整兼容 |
| `07-25-cover-blob-storage` | §14.2 | P3 | 封面原始 BLOB 存储 |
| `07-25-plugin-system-wasm` | §14.2 / §15 | P3 | 对外插件（Wasm 优先） |
| `07-25-ws-library-playlist-broadcast` | §11 限制解除 | P2 | 库/歌单变更 WS 广播 |
| `07-25-tui-cover-art` | §12 增强项 | P3 | TUI 封面显示 |
| `07-25-db-query-and-import-cli` | §4 内建不做项的后续评估 | P3 | 安全 query / import 包装 |

## 建议分期（仅规划，非承诺）

### Phase 2a — 体验与恢复（优先）
1. queue-persistence  
2. web-frontend（遥控本机 daemon）  
3. ws-library-playlist-broadcast  
4. tui-cover-art（可并行）

### Phase 2b — 浏览器播放
5. browser-local-playback（依赖/并行 web-frontend 的播放端抽象）

### Phase 2c — 内容增强
6. online-lyrics-lrc  
7. cover-blob-storage  

### Phase 3 — beets 深度 / 生态
8. beets-query-compat  
9. beets-template-compat  
10. auto-tag-musicbrainz  
11. plugin-system-wasm  
12. db-query-and-import-cli（谨慎，避免高风险 reset）

## 依赖关系（硬依赖极少）

```
queue-persistence          ─┐
ws-library-playlist-broadcast ─┼─ 可独立
tui-cover-art              ─┘
web-frontend  ──(soft)──► browser-local-playback
online-lyrics-lrc ──(soft)──► cover/lyrics API 扩展
beets-* / auto-tag / plugin / db-cli ── 相互独立
```

## 父任务职责

- 只维护任务地图、分期与跨任务契约  
- **不写业务实现代码**  
- 子任务 start 前须各自有可执行 design/implement  

## 验收（父任务）

- [x] 12 个子任务已创建且挂在本父任务下  
- [x] 每个子任务有 PRD（来源、范围、非目标、验收草案）  
- [x] 明确 **MVP 不实现** 本树能力  
- [ ] （可选）与 `docs/superpowers/README.md` 交叉链接  

## 非目标（本父任务本身）

- 不在本任务内实现任一子能力  
- 不把 MVP 回归债塞进本树（另开 fix 任务）  
- 不把 `melo db reset` 高风险能力默认纳入  
