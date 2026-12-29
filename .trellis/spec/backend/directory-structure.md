# 目录结构

> Melo **daemon / domain / API** 运行时代码的组织方式；并声明与 Web / Desktop 的仓库边界。

---

## 概述

| 单元 | 清单 | 职责 |
|------|------|------|
| **melo**（主产品） | 仓库根 `Cargo.toml`，package 名 `melo`，edition 2024 | daemon、domain、API、CLI、TUI |
| **桌面壳** | `src-tauri/Cargo.toml` | Tauri v2 WebView + sidecar 托管；**不**承载曲库业务 |
| **Web SPA** | `apps/web`（pnpm `@melo/web`） | React 产品 UI；细节见 [frontend 规范](../frontend/index.md) |

根 Cargo **不是** multi-member workspace 把 `src-tauri` 收编为 member；两套 Cargo 清单并存。pnpm workspace 只声明 `apps/web`。

`src/`（melo）主要分层：

| 层级 | 路径 | 职责 |
|------|------|------|
| Crate 根 | `src/lib.rs`、`src/main.rs` | 模块导出；CLI 入口与 tracing 初始化 |
| Core | `src/core/` | 配置、SQLite/DB、共享模型、日志、`MeloError` |
| Domain | `src/domain/` | 业务服务：library / playlist / open / player 等 |
| API | `src/api/` | Axum handler、`ApiResponse` 响应壳、OpenAPI |
| Daemon | `src/daemon/` | 进程生命周期、`AppState`、HTTP 路由、注册表 |
| CLI | `src/cli/` | clap 参数、分发、HTTP 客户端、daemon 管理 |
| TUI | `src/tui/` | `iocraft` 声明式终端界面（见 frontend 规范） |
| 测试支持 | `src/test_support.rs` | 集成测试共享 harness |
| 二进制 | `src/bin/` | 额外 binary（如 `export_openapi`） |

---

## 目录布局（melo）

```text
src/
├── main.rs                 # prepare_args → init_tracing → cli::run
├── lib.rs                  # pub mod api/cli/core/daemon/domain/tui/test_support
├── bin/
│   └── export_openapi.rs   # OpenAPI JSON 导出，供 docs:api 使用
├── core/
│   ├── config/             # Settings 加载与路径解析（MELO_DATA_DIR）
│   ├── db/                 # connection（共享池）、bootstrap、maintenance、traits
│   ├── error.rs            # MeloError / MeloResult
│   ├── logging.rs          # tracing 初始化 + StructuredLogLayer
│   ├── model/              # 共享 DTO / snapshot
│   └── runtime_templates/  # 扫描文案模板
├── domain/
│   ├── library/            # repository/、scanner、cover_cache、tag_writer、lyrics
│   ├── open/               # direct-open 格式与 service
│   ├── player/             # 纯 Rust audio_engine、queue、session、output_lock
│   ├── playlist/           # playlist service + repository
│   └── plugin/             # rquickjs 沙盒运行时、HTTP 桥与 SSRF 防护
├── api/                    # 仅 HTTP 面（薄封装 domain，如 library/{mod,artwork,roots}.rs）
├── daemon/                 # AppState、serve（主循环/自动扫描）、server 路由、auth、web_ui
├── cli/                    # 面向用户的命令（通常作为 daemon 的 HTTP 客户端）
└── tui/                    # iocraft 终端 UI（daemon 客户端）
migrations/sqlite/          # sqlx SQL migrations
tests/                      # 集成测试（公开 API）
scripts/                    # Node/Python 工具（含 desktop sidecar 准备）
apps/web/                   # 产品 Web UI（非 Rust）
src-tauri/                  # 桌面壳（独立 Cargo package）
```

---

## 模块组织

### 分层规则（与当前代码一致）

1. **`domain` 持有业务规则** — 例如 `src/domain/player/service.rs`、`src/domain/library/repository.rs`。
2. **`api` 保持轻薄** — handler 负责 HTTP ↔ domain，用 `ApiResponse` / `ApiError` 包装。
3. **`daemon` 负责运行时装配** — `AppState` 构造 DB 与服务；`server.rs` 挂载路由。
4. **`cli` / `tui` / `apps/web` 是客户端** — 经 HTTP/WS 访问已运行的 daemon（Desktop 由 sidecar 拉起 daemon）。
5. **`core` 是共享基础设施** — 不含具体功能的 HTTP 或 UI 逻辑。
6. **`src-tauri` 只做壳** — sidecar 生命周期与 WebView；不实现 domain。

### 新增功能时的落点

典型业务能力建议按下列顺序落位：

1. 模型 / DTO → `src/core/model/`（若 API/多客户端共享）
2. 持久化 → `migrations/sqlite/*.sql` + 对应 `domain/<feature>/repository`
3. 逻辑 → `src/domain/<feature>/`
4. HTTP → `src/api/<feature>.rs`，并在 `src/daemon/server.rs` 注册
5. 客户端（按需）→ `apps/web` feature / `src/cli` / `src/tui`
6. 测试 → 单元 `tests.rs`；集成 `tests/*.rs`；Web 侧 Vitest

### 反模式

- 把业务规则只写在 Axum handler 或 React 组件里
- 在 `src-tauri` 或 `apps/web` 直接打开 SQLite
- 在未决策的情况下把 melo 拆成随意多 crate 却不更新本规范
- 在大型 `*.rs` 底部堆叠单元测试（见质量规范 / `AGENTS.md`）

---

## 真实锚点

- 模块图：`src/lib.rs`
- 路由：`src/daemon/server.rs`
- 应用装配：`src/daemon/app.rs`
- Domain 根：`src/domain/mod.rs`
- Web / Desktop 边界：`apps/web/`、`src-tauri/`、[frontend 目录结构](../frontend/directory-structure.md)
