# 桌面端 Tauri 壳（Sidecar daemon）

## 状态
**planning / post-MVP · P2** — Tauri v2，方案 B（Sidecar）。

## 目标
把 `apps/web` 的构建产物包进 Tauri 桌面 app，并在 app 生命周期内托管 daemon：
- 启动 app → spawn 内嵌的 `melo` daemon 二进制（sidecar）
- 前端连 `127.0.0.1:38123`
- 退出 app → 优雅停止 daemon

用户体验：**装一个 .app/.exe/.AppImage 就能用 Melo**，无需手动 `melo daemon start`。

## In scope
- `src-tauri/` 工程结构（`tauri.conf.json`、Cargo、main.rs）
- sidecar 声明：`externalBin` 指向 `melo` daemon 二进制
- 生命周期管理：spawn / health check / graceful shutdown
- 加载 `apps/web/dist`
- 窗口：最小尺寸、标题、暗色主题
- 平台差异：macOS (.app)、Windows (.exe/.msi)、Linux (.AppImage/.deb)

## Out of scope
- 自动更新（updater，二期）
- 系统托盘 / 全局快捷键（可后续 task）
- 嵌入 daemon 逻辑（不走 C 方案）
- 移动端（Tauri v2 mobile，未来）

## 依赖
- **硬**：`07-25-web-scaffold`（要 dist 产物）
- **软**：`07-25-web-settings-i18n`（Tauri 里连接地址固定 localhost，settings 可隐藏）

## 验收
- [ ] macOS 构建 `melo.app` 可启动
- [ ] app 启动后 daemon 自动 running
- [ ] 退出 app 后 daemon 进程清理
- [ ] 前端所有 Web 功能可用（库/歌单/播放器）
- [ ] 播放通过 daemon 出声（remote 模式）
- [ ] 至少 mac 打包脚本；Windows/Linux 可后置

## 非目标
- 替代 Web 部署（两者并存）
- 嵌入 daemon（C 方案）
- 移动端
