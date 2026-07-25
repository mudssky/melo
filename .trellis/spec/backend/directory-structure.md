# 目录结构

> Melo 后端 / 运行时代码的组织方式。

---

## 概述

Melo 是**单 crate 的 Rust 应用**（`Cargo.toml` 中 package 名为 `melo`，edition 2024）。没有 multi-crate workspace，也没有 React Web 应用。

`src/` 下的主要分层：

| 层级 | 路径 | 职责 |
|------|------|------|
| Crate 根 | `src/lib.rs`、`src/main.rs` | 模块导出；CLI 入口与 tracing 初始化 |
| Core | `src/core/` | 配置、SQLite/DB、共享模型、日志、`MeloError` |
| Domain | `src/domain/` | 业务服务：library / playlist / open / player |
| API | `src/api/` | Axum handler、`ApiResponse` 响应壳、OpenAPI |
| Daemon | `src/daemon/` | 进程生命周期、`AppState`、HTTP 路由、注册表 |
| CLI | `src/cli/` | clap 参数、分发、HTTP 客户端、daemon 管理 |
| TUI | `src/tui/` | ratatui 界面（见 frontend 规范） |
| 测试支持 | `src/test_support.rs` | 集成测试共享 harness |
| 二进制 | `src/bin/` | 额外 binary（如 `export_openapi`） |

---

## 目录布局

```text
src/
├── main.rs                 # prepare_args → init_tracing → cli::run
├── lib.rs                  # pub mod api/cli/core/daemon/domain/tui/test_support
├── bin/
│   └── export_openapi.rs   # OpenAPI JSON 导出，供 docs:api 使用
├── core/
│   ├── config/             # Settings 加载与路径解析
│   ├── db/                 # connection、bootstrap、entities、migrations
│   ├── error.rs            # MeloError / MeloResult
│   ├── logging.rs          # tracing 初始化 + StructuredLogLayer
│   ├── model/              # 共享 DTO / snapshot
│   └── runtime_templates/  # 扫描文案模板
├── domain/
│   ├── library/            # repository + lyrics + scan
│   ├── open/               # direct-open 格式与 service
│   ├── player/             # backend、queue、session、factory
│   └── playlist/           # playlist service + repository
├── api/                    # 仅 HTTP 面（薄封装 domain）
├── daemon/                 # AppState、server 路由、manager、registry
├── cli/                    # 面向用户的命令（通常作为 daemon 的 HTTP 客户端）
└── tui/                    # 终端 UI（daemon 客户端）
tests/                      # 集成测试（公开 API）
scripts/                    # Node/Python 工具（非业务运行时）
```

---

## 模块组织

### 分层规则（与当前代码一致）

1. **`domain` 持有业务规则** — 例如 `src/domain/player/service.rs`、`src/domain/library/repository.rs`。
2. **`api` 保持轻薄** — handler 负责 HTTP ↔ domain，用 `ApiResponse` / `ApiError` 包装（`src/api/player.rs`、`src/api/error.rs`）。
3. **`daemon` 负责运行时装配** — `AppState` 构造 DB 与服务（`src/daemon/app.rs`）；`server.rs` 挂载路由。
4. **`cli` / `tui` 是客户端** — 尽可能通过 `src/cli/client.rs`（`ApiClient`）访问已运行的 daemon。
5. **`core` 是共享基础设施** — 不含具体功能的 HTTP 或 TUI 逻辑。

### 新增功能时的落点

典型业务能力建议按下列顺序落位：

1. 模型 / DTO → `src/core/model/`（若 API/TUI 共享）
2. 持久化 → `src/core/db/entities/` + `src/core/db/migrations/` 下 migration
3. 逻辑 → `src/domain/<feature>/`
4. HTTP → `src/api/<feature>.rs`，并在 `src/daemon/server.rs` 注册
5. CLI 面（可选）→ `src/cli/args.rs` + `src/cli/run.rs` 分发
6. 测试 → 单元测试用同目录 `tests.rs`；集成测试放 `tests/*.rs`

### 反模式（当前不采用 / 应避免）

- 把业务规则只写在 Axum handler 里
- 在没有明确 monorepo 决策时再拆第二个 package/crate
- 在大型 `*.rs` 源文件底部堆叠单元测试（见质量规范）

---

## 真实锚点

- 模块图：`src/lib.rs`
- 路由：`src/daemon/server.rs`
- 应用装配：`src/daemon/app.rs`
- Domain 根：`src/domain/mod.rs`
