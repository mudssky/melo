# 听歌统计与播放足迹体系：单曲/歌单统计、设备记录与历史时间轴（已完成）

## Confirmed Decisions (2026-12-29)

1. **追加式流水底座（`play_events` + `client_devices`）**：永久记录每次播放的起止时间、实际收听秒数、总时长、完整听完、跳过、来源上下文与设备标识，并绑定稳定 `audio_hash`（曲库迁移重扫不断档）；保留原始明细，日后随时可调整统计口径或按需加预聚合汇总表（Rollup）。
2. **默认统计口径**：单次实际收听 `>= 30 秒` 或 `>= 50%` 曲长或自然播完计为一次「有效播放」；自然播完或 `>= 85%` 曲长计为一次「完整听完」；`< 15 秒` 且未听完记为「跳过」。
3. **多设备管理与自定义昵称**：自动识别终端设备（如 `Edge · Windows` / `Melo Desktop · macOS`），支持在设置页「听歌设备管理」给任意设备起昵称并实时同步到所有历史足迹与播放记录中。
4. **交付范围**：
   - Phase 1 全链路落地：SQLite 迁移 `20261229000008_listening_stats_and_devices.sql`、Rust `domain::stats` + `/api/stats/*` + `/api/devices/*`、OpenAPI & TS 契约、Web 全端精准收听时长上报（含 `pagehide` 退出 `keepalive` 兜底）；
   - 四大前端视图：单曲听歌足迹抽屉（`SongFootprintDrawer`）、歌单/文件夹/专辑头部统计条与探索度（`ContextStatsStrip`）、全局「听歌足迹」总览与时间轴页（`ListeningStatsView`）、设置页「听歌设备管理」（`DeviceManagementPanel`）。

## Checklist

- [x] 确认统计维度、有效播放/完整听完口径与设备昵称管理方案
- [x] 新增 `play_events` + `client_devices` 迁移与 `audio_hash` 稳定归集
- [x] 实现后端 `domain::stats`、HTTP API、OpenAPI 导出与 Rust 单元/集成测试
- [x] 接入前端精准收听时长上报、单曲足迹抽屉、歌单/专辑统计条、全局听歌足迹页与设备管理面板
- [x] 跑通 `pnpm web:build && pnpm qa && cargo deny check` 并热更新 `ser8` 验证
