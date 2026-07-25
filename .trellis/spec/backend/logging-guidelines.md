# 日志规范

> Melo 中基于 tracing 的日志实现约定。

---

## 概述

| 主题 | 实际选择 |
|------|----------|
| 库 | `tracing` + `tracing-subscriber` |
| 应用层 | 自定义 `StructuredLogLayer`，见 `src/core/logging.rs` |
| 组件 | `LogComponent::Cli` / `LogComponent::Daemon` |
| 配置 | `Settings.logging*`，见 `src/core/config/settings.rs` |
| CLI 覆盖 | `--verbose`、`--log-level`、`--no-log-prefix`、`--daemon-log-level`，经 `src/cli/global_flags.rs` 解析 |

入口：`src/main.rs` 选择组件（`daemon run` → Daemon，否则 CLI）并调用 `init_tracing`。

---

## 日志级别

配置类型为 settings 中的 `LoggingLevel`（默认偏安静终端，settings/测试中偏 warning 一类默认）。

解析顺序（真实逻辑在 `resolve_logging_options`）：

1. 组件对应的显式 CLI 覆盖
2. 否则组件配置（`logging.cli` / `logging.daemon`）
3. 否则全局 `logging.level`
4. `--verbose` 至少把 CLI 有效级别抬到 Info

使用建议（与项目实践一致）：

| 级别 | 何时使用 |
|------|----------|
| error | 命令/daemon 硬失败 |
| warn | 可恢复降级 / fallback |
| info | 生命周期里程碑（daemon 启动、扫描阶段等；受 verbose/配置控制） |
| debug/trace | 深度诊断；优先依赖 verbose 或文件日志 |

---

## 结构化日志

### 终端

- 可选 **前缀**（settings 中的 `[cli]` / `[daemon]` 文案），由 `prefix_enabled` / `--no-log-prefix` 控制。
- 交互使用时以人类可读 pretty 输出为主。

### 文件

- Daemon 可启用 JSON 文件日志（`logging.daemon.file_enabled` + `file_path`）。
- 集成测试期望：JSON 行包含 `"component": "daemon"`（`tests/cli_remote.rs` 中 `daemon_run_writes_json_logs_to_daemon_file`）。

### 运行时上下文

- 可用 `RuntimeLogContext { session_id, command_id }` 关联一次 CLI 调用。
- `main`/run 路径附近会使用 `MELO_COMMAND_ID` 等环境辅助。

---

## 该记 / 不该记

**应该记录**

- Daemon 生命周期与 prepare 失败（verbose CLI 需要稳定摘录）
- verbose 下的扫描 / open 阶段标记
- 意外 domain 映射失败（error 级别）

**不要记录**

- 密钥、token、类 cookie 值（settings dump 中也不应出现）
- 每次轮询都在 info 打完整曲库路径遍历
- 高频播放进度 tick 打到 info（用 debug，或交给 TUI 本地 clock）

---

## 初始化模式

1. 在完整 clap 分发前解析全局 flag（`src/cli/global_flags.rs`）。
2. 加载 settings。
3. `resolve_logging_options(settings, component, overrides)`。
4. 每个进程只调用一次 `init_tracing(...)`。

单元覆盖：`src/core/logging/tests.rs`。

---

## 真实锚点

- `src/core/logging.rs`
- `src/core/logging/tests.rs`
- `src/main.rs`
- `src/cli/global_flags.rs`
- `src/core/config/settings.rs`（logging 段）
- `tests/cli_remote.rs`（JSON 文件日志断言）
