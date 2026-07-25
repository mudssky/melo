# Melo Desktop (Tauri Sidecar)

顶层 `src-tauri/`：Tauri v2 壳 + 内嵌 `melo` daemon sidecar，WebView 加载 `apps/web`。

## 架构

```
Tauri App
├── WebView  → apps/web (dev: Vite :5173 / prod: dist)
└── Sidecar  → binaries/melo-*  (melo daemon run @ 127.0.0.1:38123)
```

- 启动 app → spawn sidecar `melo daemon run`（`MELO_BASE_URL=http://127.0.0.1:38123`）
- 前端默认连 `http://127.0.0.1:38123`（与 `apps/web` DEFAULT_MELO_BASE_URL 一致）
- 也可 `invoke('daemon_base_url')` 查询壳解析到的地址
- 退出 app → 先 POST `/api/system/shutdown`，再 kill sidecar

## 前置

- Rust toolchain + macOS 桌面构建依赖
- pnpm workspace（根目录）
- 本机可 `cargo build` 产出 `melo` 二进制

## 开发

```bash
# 1) 准备 sidecar 二进制（debug）
pnpm desktop:prepare

# 2) 启动（会同时起 Vite + Tauri WebView + sidecar）
pnpm desktop:dev
```

等价拆分：

```bash
pnpm desktop:prepare
pnpm exec tauri dev
# 或
cd src-tauri && cargo tauri dev
```

## 打包

```bash
# release sidecar + web dist + .app
pnpm desktop:build
```

产物大致在 `src-tauri/target/release/bundle/`（macOS `.app` 等）。

一期 macOS 可 unsigned 分发；签名/公证另开任务。

## Sidecar 二进制命名

Tauri `externalBin: ["binaries/melo"]` 会按 host triple 查找：

| 平台 | 文件 |
|------|------|
| macOS Apple Silicon | `binaries/melo-aarch64-apple-darwin` |
| macOS Intel | `binaries/melo-x86_64-apple-darwin` |
| Windows | `binaries/melo-x86_64-pc-windows-msvc.exe` |
| Linux | `binaries/melo-x86_64-unknown-linux-gnu` |

`pnpm desktop:prepare` 会从 `target/{debug,release}/melo` 拷贝并重命名。

## WebView ↔ daemon

- **dev**：Vite `http://localhost:5173`，API 直连 `http://127.0.0.1:38123`（daemon 已开 CORS）
- **prod**：嵌入 `apps/web/dist`，同样直连 localhost daemon
- 不在壳内做 HTTP 代理（一期）

## 端口冲突

sidecar 使用固定 `MELO_BASE_URL=http://127.0.0.1:38123`。若端口被占，daemon 启动失败，请先停掉已有 `melo daemon` 再开桌面端。
