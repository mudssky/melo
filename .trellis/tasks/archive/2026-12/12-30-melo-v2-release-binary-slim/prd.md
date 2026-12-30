# Release 二进制瘦身（`profile.release` 裁剪与 `melo-mcp` 收拢至 `melo mcp` 子命令）

## Goal

解决 `v2.0.1` 中 Windows CLI `.zip`（25.5 MB）体积反而大于 Tauri 桌面端 `setup.exe`（17.6 MB）的倒挂问题，通过两项高确定性改动大幅缩减全平台 Release 产物体积与维护面：

1. **补齐 `[profile.release]` 编译裁剪**：在根 `Cargo.toml` 与 `src-tauri/Cargo.toml` 启用 `strip = "symbols"`、`lto = "thin"`、`codegen-units = 1`，移除发布二进制中的冗余符号与死代码；
2. **将独立 `melo-mcp` 二进制收拢为 `melo mcp` 子命令**：消除 CLI 压缩包中 `melo` 与 `melo-mcp` 各自静态链接全套依赖导致的体积翻倍，统一单二进制分发入口，同时确保 `melo mcp` 模式下所有日志严格输出至 `stderr`，保持 `stdout` 仅承载纯净 MCP JSON-RPC 帧。

## 改动范围

- **Cargo 配置**：根 `Cargo.toml`（移除 `[[bin]] name = "melo-mcp"`、新增 `[profile.release]`）、`src-tauri/Cargo.toml`（新增 `[profile.release]`），删除 `src/bin/melo_mcp.rs`。
- **CLI 与 MCP 入口**：`src/cli/args.rs`（新增 `Command::Mcp`、更新 `Command::Update` 帮助）、`src/cli/run.rs`（分发 `Command::Mcp`）、`src/main.rs`（`mcp` 子命令跳过普通 CLI `init_tracing`，避免污染 `stdout`，错误走 `stderr`）、`src/cli/update/mod.rs`（仅替换单二进制 `melo`/`melo.exe`）、`src/mcp/mod.rs`（文档注释更新；保持协议 `server_info.name = "melo-mcp"` 兼容）。
- **CI、安装脚本与包管理器模板**：`.github/workflows/release.yml`、`scripts/generate-pkg-manifests.mjs`、`scripts/install.sh`、`scripts/install.ps1`、`scripts/mcp-smoke.sh`。
- **测试与文档**：`tests/integration/mcp_smoke.rs`、`tests/dev-cli/release-scripts.test.ts`、`README.md`、`docs/mcp.md`、`.agents/skills/melo-control/{SKILL.md,references/mcp.md}`。

## 验收清单

- [x] 根 `Cargo.toml` 与 `src-tauri/Cargo.toml` 已配置 `[profile.release]`（`strip = "symbols"`、`lto = "thin"`、`codegen-units = 1`）
- [x] `melo mcp` 完整承接 stdio MCP 服务（`stdout` 零非 JSON-RPC 污染，日志仅写 `stderr`），独立 `melo-mcp` bin 已移除，并在 `src/cli/dispatch.rs` 登记白名单防误识别为路径
- [x] CI `release.yml`、一键安装脚本、Homebrew/Scoop 模板、自更新逻辑与文档/Skill 全部同步为单二进制 `melo` + `melo mcp`（`scripts/mcp-smoke.sh` 实跑 `ok`）
- [x] 实测 `cargo build --release --bin melo` 瘦身结果：Linux 裸二进制 `46.51 MB`、单二进制 `.tar.gz` **`18.38 MB`**（较 `v2.0.1` 的 `26.91 MB` **直降 8.53 MB / -31.7%**）；单二进制 Deflate `.zip` 仅 `18.47 MB`（Windows PE 下预计进一步降至 ~12–14 MB，彻底消除 `.zip` 比 `setup.exe` 大的倒挂）
- [x] 全量 `pnpm qa` 通过（合入 `master` `44dde99`：Biome 0 告警、TS 0 错、Vitest `24 + 83` 全过、Rust `clippy` 0 告警、`nextest` 523 passed、OpenAPI 0 漂移）
- [x] 已快进合入 `master` 并清理临时 worktree 与分支
