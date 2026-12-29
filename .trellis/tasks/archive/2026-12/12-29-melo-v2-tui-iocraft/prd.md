# 使用 iocraft 重写极简声明式 TUI 遥控界面

## Goal

删除原有 7,000+ 行手写 `ratatui` 多模块代码（连带移除 `ratatui`、`inquire`、`viuer` 依赖），采用 `iocraft` 重写**极简轻量终端遥控器**，保持代码精炼、不与桌面端/WebUI 争抢主力精力；CLI 非 TTY 与 `--json` 管道调用保持稳定顺畅。

## Key Decisions

- **明确定位（轻快遥控器，不做重后台）**：只保留核心高频遥控视图——正在播放状态与进度、实时同步滚动歌词、播放队列操作、快速模糊搜歌切歌；曲库大表管理、刮削编辑与插件设置统一交给桌面端/WebUI。
- **信息前置**：遵循紧凑视口原则，将当前曲目、音频规格（如 `FLAC 24-bit/96kHz · Exclusive`）与核心操作前置展示，不堆砌低价值装饰。
- **非 TTY 友好**：管道或传入 `--json` 时直接输出纯文本/JSON，不强行接管终端。

## Checklist

- [x] 移除旧 `src/tui/` 的 `ratatui` 多模块实现及 `ratatui` / `inquire` / `viuer` 依赖
- [x] 基于 `iocraft` 落地轻量终端遥控器（正在播放 + 实时歌词 + 队列 + 模糊搜歌切歌），对接 v2 daemon HTTP/WS 契约
- [x] 保持 CLI 非 TTY 与 `--json` 模式回归通过
- [x] `pnpm qa` 全部通过
