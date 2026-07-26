# 后MVP 路线图 — 跨任务契约

## Web 技术栈（锁定）
- **React 19 + TypeScript + Vite**
- 包管理：仓库已有 **pnpm**；建议 `web/` 或 `apps/web` 子包
- 质量：`Vitest` + 现有 `Biome`/`tsc` 管线接入 `pnpm qa:ts`
- HTTP：基于 `docs/openapi/melo.openapi.json` 生成或手写 typed client
- 实时：播放态优先现有 `/api/ws/*`；库变更待 `ws-library-playlist-broadcast`

## 播放语义（重要）
| 模式 | 谁出声 | 任务 |
|---|---|---|
| Remote control | daemon 宿主 mpv/rodio | web-player-shell（默认） |
| Browser local | 用户浏览器解码 | browser-local-playback（后置） |

WebUI MVP **只做遥控**，避免与「浏览器播放」混在一个 PR。

## API / 安全
- 继续 `ApiResponse<T>` + OpenAPI
- 开发：Vite proxy → daemon；生产：Caddy/同源或显式 CORS
- `docs=network` / `0.0.0.0` 仅局域网验收级；正式 Web 需鉴权方案（settings 任务记录）

## 与 TUI 关系
- 能力对齐：库 / 歌单 / 队列 / 播放控制
- 不要求 UI 像素一致；交互模型可参考 TUI 多视图

## 非 Web 任务
见各子 PRD；实现时不破坏 MVP CLI/TUI 契约。


## Tauri 桌面端（B 方案：Sidecar）
- 前端 SoT：`apps/web/dist`（与 Web 部署共享）
- Tauri 壳：`src-tauri/`，声明 daemon 为 `externalBin` sidecar
- 生命周期：app 启动 spawn daemon，退出 kill
- 任务：`07-25-desktop-tauri-shell`（挂在 web-frontend 伞下）
- 一期打包目标：macOS；Windows/Linux 预留
- 不走嵌入式（C 方案），不改 daemon 架构

## Monorepo 布局
```
melo/
├── apps/web/        # 前端 SoT（Vite+React）
├── src-tauri/       # Tauri 桌面壳
├── src/             # Rust daemon
├── scripts/
├── pnpm-workspace.yaml   # packages: ['apps/web']
└── Cargo.toml
```
