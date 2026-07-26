# Melo 迭代备忘（Web 基本验收后）

> 日期：2026-07-26  
> 状态：基本功能已可日常试听；Trellis 一期/Web 伞任务已归档。  
> 任务树：`.trellis/tasks/07-26-iteration-roadmap/`

## 现在站在哪

| 层 | 结论 |
|---|---|
| Daemon + 播放 + session | 底座可用（含 queue 持久化） |
| Library / Playlist API | 主路径齐；smart sync 仍 no-op |
| TUI | 可用，封面/体验为增强 |
| Web | **刚过基本验收**：点歌即播、浏览器出声、三态循环 |
| 事件总线 | Library/Playlist 事件已有，Web 未吃满 |
| 桌面 / 插件 / 在线歌词 | 有代码或配置口，未产品化 |

## 原则

1. **一条主路径打磨透再开旁支**：`扫库 → 点歌 → 浏览器听 → 队列/循环`。
2. **客户端语义不分流**：新 API 写清是否出声、是否改 queue、是否写 session。
3. **后端事件 > 前端轮询堆特例**。
4. **已取消不复活**：auto-tag、完整 beets 查询/模板兼容、默认 `db reset`。
5. **父任务只做地图与契约**，子任务可开工才 `task.py start`。

## 分期（Wave）

| Wave | 主题 | 成功标准 | 子任务 |
|---|---|---|---|
| **0** | 稳听感 | 点 20 次不怪跳；契约进门禁；可一键冒烟 | playback-hardening · api-contract-ci · acceptance-smoke |
| **1** | 库即真相 | 打开即现场；扫库/改歌单 UI 自更新；smart sync 真刷新 | session-bootstrap · ws-client-refresh · smart-playlist-sync · task-progress-ui |
| **2** | 管理深度 | 多选批量、歌词封面可见、organize 闭环、最近播放 | batch-ops · lyrics-cover · organize · play-history |
| **3** | 扩展与壳 | 官方 1–2 能力可开；桌面包能装能连 | official-plugin · desktop-tauri-pack |

## 推荐开工顺序

```
Wave0 可并行：hardening ∥ api-contract-ci → acceptance-smoke（依赖前两者稳定）
Wave1：session-bootstrap ∥ ws-refresh ∥ smart-sync（progress-ui 可后）
Wave2：按体感挑；batch 与 history 可并行
Wave3：Web/库稳后再做
```

## 明确不建实现任务

| 项 | 原因 |
|---|---|
| Auto-tag / MusicBrainz | 战略砍掉，高成本 |
| Beets 查询/模板 100% 兼容 | 战略砍掉；需要时做 **Melo 自有强查询** |
| 默认提供 `db reset` | 高风险，永不默认纳入活跃树 |

## 与旧 post-MVP 树关系

旧树 `07-25-melo-post-mvp-roadmap` 已 completed/归档（Web 伞、queue 持久化、事件总线等）。  
**本树不重复立项「再实现一遍」**，只跟进验收后的下一刀：硬化、接线、产品深度。

详细契约与文件归属见父任务 `prd.md` / `design.md` / `implement.md`。

## 并行轨：Agent / CLI / MCP

控制面与 Agent 面**不在本树实现**，见：

- 备忘：`docs/roadmap-agent-cli-mcp.md`
- 任务树：`.trellis/tasks/07-26-agent-cli-mcp-roadmap/`

与本树共享播放出声语义表与 OpenAPI；`src/cli/**` / MCP 由该树独占文件所有权。

## 相关

- **一键 HTTP 冒烟**：`scripts/acceptance/README.md`（`./scripts/acceptance/smoke-playback.sh`）

- 远端多设备：`docs/roadmap-remote-multi-device.md`（`07-26-remote-multi-device`）
