# Melo Desktop (Tauri Sidecar)

顶层 `src-tauri/`：Tauri v2 壳 + 内嵌 `melo` daemon sidecar，WebView 加载 **同一套** `apps/web`。

## 架构

```
Tauri App
├── WebView  → apps/web (dev: Vite :5174 / prod: dist, base=./)
└── Sidecar  → binaries/melo-<host-triple>  (`melo daemon run` @ 127.0.0.1:38123)
```

- **启动**：若 `38123` 已有 daemon → **复用**（不 spawn、退出不 kill）；否则 spawn sidecar。
- **前端 baseURL**：`DEFAULT_MELO_BASE_URL=http://127.0.0.1:38123`；桌面 WebView 经 `isTauriRuntime()` 默认走该地址（不依赖 Vite proxy）。
- **查询**：`invoke('daemon_base_url')`（可选）。
- **退出**：仅当本壳 **owns** sidecar 时 POST `/api/system/shutdown` 再 kill。

## 前置

| 依赖 | 说明 |
|------|------|
| Rust stable | `rustc`/`cargo`；能 `cargo build --bin melo` |
| Node + pnpm | 仓库根 workspace |
| Tauri CLI | 根 devDependency `@tauri-apps/cli`（`pnpm exec tauri`） |
| macOS | Xcode CLT；首次可能需同意许可 |
| Linux | webkit2gtk 等系统依赖见 [Tauri 文档](https://v2.tauri.app/start/prerequisites/) |

## 开发

```bash
# 在仓库根
pnpm install

# 准备 sidecar（debug melo → src-tauri/binaries/melo-<triple>）
pnpm desktop:prepare

# 一键：prepare + tauri dev（会跑 beforeDevCommand = @melo/web dev @ :5174）
pnpm desktop:dev
```

等价拆分：

```bash
pnpm desktop:prepare
pnpm exec tauri dev
```

### 与纯 Web 并行

| 场景 | 命令 | daemon |
|------|------|--------|
| 仅浏览器 | `pnpm --filter @melo/web dev` | 自起 `melo daemon run` 或已有实例；Vite 代理 `/api` → 38123 |
| 仅桌面 | `pnpm desktop:dev` | 壳自动 sidecar 或复用 38123 |
| 两者同时 | **共用一个 daemon**（推荐先起 daemon，再开 Web + Desktop） | 桌面检测到端口占用会复用，**不会**再 spawn |

不要让两个 **互不相关** 的 melo 进程写同一 SQLite 数据目录。

## 检查 / 打包

```bash
# 确保 triple 二进制存在后 cargo check 壳 crate
pnpm desktop:check

# release sidecar + web dist + 系统安装包
pnpm desktop:build
```

产物大致：`src-tauri/target/release/bundle/`（macOS `.app` / `.dmg` 等，视 targets）。

`beforeBuildCommand` 会执行 `pnpm --filter @melo/web build`（`base=./` 当 `TAURI_ENV_PLATFORM` 存在）。

## 未签名 / 分发限制（一期）

- **本任务不上架** App Store / Microsoft Store，**不做** Apple 公证流水线。
- **macOS**：未签名 `.app` 可能被 Gatekeeper 拦截 → 右键打开或「系统设置 → 隐私与安全性」允许；开发用 `tauri dev` 无此问题。
- **Windows**：SmartScreen 可能警告未知发布者；需用户「仍要运行」。
- **企业分发**：自行签名；CI 公证另开任务。

## Sidecar 二进制命名

`externalBin: ["binaries/melo"]` 按 host triple 查找：

| 平台 | 文件 |
|------|------|
| macOS Apple Silicon | `binaries/melo-aarch64-apple-darwin` |
| macOS Intel | `binaries/melo-x86_64-apple-darwin` |
| Windows | `binaries/melo-x86_64-pc-windows-msvc.exe` |
| Linux | `binaries/melo-x86_64-unknown-linux-gnu` |

```bash
pnpm desktop:prepare              # cargo build --bin melo (debug) + copy
pnpm desktop:prepare:release      # release profile
node scripts/prepare-desktop-sidecar.cjs --ensure   # 已有则跳过
node scripts/prepare-desktop-sidecar.cjs --skip-build  # 只 copy
```

## 排障

| 现象 | 处理 |
|------|------|
| `resource path binaries/melo-… doesn't exist` | `pnpm desktop:prepare` |
| sidecar spawn 失败 | 看控制台 `[melo-sidecar]`；确认 triple 文件可执行 |
| health 红 / 未连接 | Settings 确认 baseURL `http://127.0.0.1:38123`；或先手动 `melo daemon run` |
| 端口冲突写库 | 只保留一个 daemon；壳会复用已占用的 38123 |
| devUrl 连不上 | Vite 端口为 **5174**（`apps/web/vite.config.ts` 与 `tauri.conf.json` 已对齐） |

## 非目标

- 壳内不实现曲库业务 / 不直连 SQLite
- 不在壳内做 HTTP 反向代理（一期）
- 不改播放 local/remote 语义
