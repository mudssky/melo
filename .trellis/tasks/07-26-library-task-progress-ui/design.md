# 设计：任务进度 UI

## 数据
- 现有 `RuntimeTask` / TuiSnapshot 任务字段（核对 `src/core/model/runtime_task.rs`）
- 优先 WS 推送；无则短轮询 status

## UI
- Library 布局顶区或全局 toast/banner
- 显示 phase、indexed/discovered、current item（若有）

## 权限
只读展示；取消任务若 API 已有再接，没有则本任务不硬造。
