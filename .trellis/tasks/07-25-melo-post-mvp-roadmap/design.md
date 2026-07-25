# 后MVP 路线图 — 技术设计（索引）

## 原则

1. **MVP 冻结**：当前 `dev` 上的 CLI/daemon/TUI 闭环不因本树而改契约，除非子任务 PR 明确 breaking。  
2. **扩展点复用**：metadata reader / smart playlist / organize matcher / import hooks（设计 §15）。  
3. **Web 双输出**（设计 §2）：`daemon` 播放 vs `browser` 播放是两条输出路径，API 契约应可共享 queue/library，播放后端可插拔。  
4. **插件**：若做，优先 Wasm 边界，禁止一期方向的原生 ABI 动态库。

## 跨任务契约草案

| 主题 | 约定 |
|---|---|
| API | 继续 `ApiResponse<T>` + OpenAPI；Web 客户端只走 HTTP/WS |
| 播放 | `PlayerBackend` trait 已存在；browser 端是新 backend/输出，不塞进 TUI |
| 鉴权 | 网络暴露时后续需鉴权/CORS；一期 docs=network 仅局域网验收级 |
| 数据 | queue 持久化独立表或 JSON blob；不破坏现有 songs/playlists schema 的可迁移性 |
| i18n | help-i18n 已落地；Web UI 文案可复用 locales 或独立前端 i18n |

## 与 phase-1 plan 的关系

`2026-04-09-melo-phase-1.md` Task 1–6/11 勾选与代码大体已落地；Task 7–10/12 勾选滞后但能力已由后续 rebaseline/superpowers 任务覆盖。  
**本树不重开 phase-1 实现切片**，只跟踪 §14.2 与后续产品能力。

## 子任务设计

各子任务独立写 design.md；本文件只作索引。实现顺序见 PRD 分期。
