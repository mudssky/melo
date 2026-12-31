# CLI 终端人类可读输出与智能单位换算

## Goal

改善 `melo` CLI 在交互终端下直接输出大量原始 JSON、字节数/时长缺乏人类可读单位换算的体验问题，同时保持脚本与 Agent（非 TTY 管道 / `--format json`）100% 兼容。

## Scope

1. **TTY 自适应默认格式**：
   - `stdout.is_terminal() == true` 且未显式指定 `--format` / `--json` 时，默认 `OutputFormat::Human`；
   - 非 TTY（管道、重定向、测试、Agent 子进程）默认保持 `OutputFormat::Pretty`，显式 `--format json|pretty|human` / `--json` 始终优先生效。
2. **统一人类可读格式化层（`src/cli/human.rs` + `emit_with_human`）**：
   - 字节大小自动换算 `B / KB / MB / GB`；
   - 时长/耗时自动换算 `mm:ss` / `h:mm:ss`、`ms / s / m s`；
   - 千分位计数、百分比与 CJK 宽字符对齐表格；
   - `emit_success` 在 `Human` 模式下升级为通用缩进键值渲染，并自动对字节/时长/耗时字段进行单位换算。
3. **高频命令专属人类可读排版**：
   - `melo library covers stats` / `compress`
   - `melo library stats` / `list` / `search` / `show`
   - `melo library recognize status` / `fingerprint status`
   - `melo library sidecars scan` / `pack`
   - `melo library duplicates`
   - `melo status`

## Out of Scope

- 不修改 HTTP API JSON 响应结构（仍保持原始 `byte_size` 等精确数值）。
- 不修改非 TTY 默认输出契约与既有 `--format json` / `--format pretty` 行为。

## Acceptance Criteria

- [x] TTY 未传 `--format` 时默认 `OutputFormat::Human`，非 TTY 保持 `OutputFormat::Pretty`
- [x] `src/cli/human.rs` 覆盖单位换算、CJK 表格对齐、通用键值渲染及高频命令专属渲染，并补齐单元测试（`src/cli/human/tests.rs`）
- [x] `src/cli/output.rs` 提供 `emit_with_human` 并将 `emit_success` 的 `Human` 分支接入通用人类可读渲染
- [x] 高频 CLI 子命令接入专属人话渲染，`--format json` / `--format pretty` 输出保持原 JSON 不变
- [x] `pnpm qa:rs` 与 `pnpm docs:api:check` 全部通过，本机 `melo` 二进制实测终端可读输出生效

## Delivery & Verification

- **变更文件**：
  - `src/cli/human.rs`、`src/cli/human/tests.rs`、`src/cli/mod.rs`
  - `src/cli/global_flags.rs`、`src/cli/global_flags/tests.rs`、`src/cli/args.rs`
  - `src/cli/output.rs`、`src/cli/run.rs`、`src/cli/library/run.rs`
- **验证证据**：
  - `rustfmt --edition 2024 --check`（本次 9 个文件）：通过
  - `cargo clippy --workspace --all-targets --no-deps -- -D warnings`：0 警告通过
  - `cargo nextest run --workspace`：610 passed, 0 failed（含新增 5 项 `cli::human` 与 1 项 TTY 默认格式单测）
  - `pnpm docs:api:check`：通过
  - `cargo build --profile release-fast --bin melo` 并原子更新 `~/.local/bin/melo`
- **规范**：无需更新 — `task spec match --git-diff` 未命中或冲突活跃规范，TTY/非 TTY 输出分层与单位换算已由 `cli::global_flags` / `cli::human` 单元测试与 rustfmt/clippy 充分兜底。
