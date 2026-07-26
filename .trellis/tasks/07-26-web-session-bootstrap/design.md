# 设计：Web session bootstrap

## 数据源
- `GET /api/player/status`（及现有 WS 首包）
- 后端 `PlayerSessionStore` 已在 daemon 启动恢复

## UI 行为
1. App 挂载 → 拉 status 写入 `playbackStore`
2. queue 列表组件用同一 snapshot
3. local：显示 current 但不 `play()`，除非用户点播放或 playNow
4. remote：跟随 snapshot playback_state

## 与 hardening
依赖 Wave0 保护窗，避免 bootstrap 与首包 WS 双写抖动。
