# 设计：Tauri 桌面壳打包

## 1. 目标与决策
Web 稳后，使 `pnpm desktop:dev` / `pnpm desktop:build` 产出可连 **本机 daemon（sidecar 或已运行实例）** 的桌面应用；**复用 `apps/web` 前端**，不重做 UI。

## 2. 现状锚点
- `src-tauri/tauri.conf.json`：`frontendDist=../apps/web/dist`，`devUrl=http://localhost:5173`，`externalBin: binaries/melo`
- `scripts/prepare-desktop-sidecar.cjs`：cargo build melo → `src-tauri/binaries/melo-<triple>`
- `package.json`：`desktop:prepare|prepare:release|dev|build|check`
- `src-tauri/src/lib.rs`：`DEFAULT_DAEMON_BASE_URL=http://127.0.0.1:38123`

## 3. 架构
```
Tauri shell
  ├─ Web UI (同 apps/web 产物)
  ├─ sidecar melo（externalBin）可选自动拉起
  └─ 或连接已存在的 loopback daemon
```
- 连接体验：默认 baseURL 与 Web settings `ConnectionForm` 一致；桌面可预填 38123。
- sidecar 生命周期：dev 可外部 daemon；release 文档写清「首启拉起 / 用户自管」选定一种并实现最小可用。

## 4. 方案决策
| 项 | 决策 |
|---|---|
| UI | 不 fork 另一套前端 |
| 出声 | 仍遵循 local/remote；桌面默认建议 local 浏览器引擎出声或跟设置 |
| 码签 | 文档标明未签名 macOS/Windows 限制；本任务不上架商店 |
| 工作目录 | 避免依赖 `/Volumes` 写死；用 app data 目录若需写配置 |

## 5. 边界
- 无 App Store / 微软商店上架流程。
- 不改播放核心语义与 daemon 单实例 SQLite 契约。
- 不破坏纯 Web `pnpm --filter @melo/web dev` 路径。

## 6. 风险
| 风险 | 缓解 |
|---|---|
| sidecar 与外部 daemon 抢端口 | 检测 38123；占用则复用 |
| 码签/公证 | 文档；dev 用 `tauri dev` |
| 路径/权限 | 测用户目录音频访问说明 |
| prepare 脚本失败 | `desktop:check` + README 排障 |
