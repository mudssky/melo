# 设计：扫库与运行时任务进度 UI

## 1. 目标与决策
长时间 `library scan` / open 目录后台任务在 Web 可见进度与失败，消灭「点了没反应」。  
**数据权威**：`RuntimeTaskSnapshot`（`src/core/model/runtime_task.rs`）经 `RuntimeTaskStore`（`src/daemon/tasks.rs`）广播；TUI 已消费于 `TuiSnapshot.active_task`。

## 2. 数据源优先级
1. **首选**：`GET /api/tui/home` 或现有聚合快照中的 `active_task`（若 Web 不想绑 TUI 语义，可抽只读字段）。
2. **推送**：`/api/ws/tui` 已订阅 `runtime_tasks().subscribe()` 并重发全量 TuiSnapshot（`src/api/ws.rs`）——可复用该通道只读 `active_task`。
3. **降级**：无 WS 时 1–2s 轮询 `active_task` 来源（同一 HTTP）。

**本任务允许**新增轻量 `GET /api/system/tasks/active`（或挂在 `/api/system/health` 扩展）若不愿 Web 依赖 `/api/tui/home`；须进 OpenAPI 并由 api-contract 门禁覆盖。默认优先复用 tui 通道，少造 API。

## 3. UI
- 全局 banner（`AppShell` 顶）或 `LibraryLayout` 顶区：
  - phase：Discovering / Prewarming / Indexing / Completed / Failed
  - `indexed_count/discovered_count`、`current_item_name`、`source_label`
  - Failed：`last_error` 摘要 + dismiss
  - Completed：短时展示后自动消失（对齐 store success_ttl 语义，前端亦可 3–5s dismiss）
- 不提供「取消任务」除非已有 cancel API（当前无则不做）。

## 4. 与 ws-refresh 关系
- 进度 UI 显示进行中；`LibraryEvent::ScanCompleted` 由 `ws-client-library-refresh` 负责 invalidate 列表。
- 两任务可并行：进度订 tui/task 通道；列表订 library 通道。禁止用列表轮询冒充进度。

## 5. 边界
- 不重写任务编排；仅只读展示 `RuntimeTaskKind::LibraryScan`。
- 不改扫描算法与 TTL 策略（除非 bug）。
- TUI 已有展示则只对齐文案 key，不强制改 TUI。

## 6. 风险
| 风险 | 缓解 |
|---|---|
| Web 绑死 TuiSnapshot 形状 | 映射层只取 active_task；或薄 REST |
| 完成态闪烁 | 与 store TTL 一致；前端 min display |
| 多任务未来扩展 | UI 按 Option 单任务；枚举 kind 预留 |
| 事件风暴 | 进度通道独立，不 invalidate 全库每 tick |
