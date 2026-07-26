# Daemon 运维面

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

提供完整 daemon 生命周期、注册发现、DB 启动初始化、观测与文档访问控制。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-11-melo-daemon-management-surface-design.md`
- `docs/superpowers/specs/2026-04-11-melo-daemon-registration-formats-and-tui-help-design.md`
- `docs/superpowers/specs/2026-04-11-melo-dev-install-daemon-stop-design.md`
- `docs/superpowers/specs/2026-04-12-database-bootstrap-on-daemon-start-design.md`
- `docs/superpowers/specs/2026-04-12-melo-daemon-cli-observability-and-docs-access-design.md`

### Plans
- `docs/superpowers/plans/2026-04-11-melo-daemon-management-surface.md`
- `docs/superpowers/plans/2026-04-11-melo-daemon-registration-mpv-and-tui-help.md`
- `docs/superpowers/plans/2026-04-12-database-bootstrap-on-daemon-start.md`
- `docs/superpowers/plans/2026-04-12-melo-daemon-cli-observability-and-docs-access.md`


## 范围


- `daemon start/status/doctor/logs/docs/stop/restart/ps`
- registry 驱动发现与端口避让
- daemon 启动前 DB 目录与 schema bootstrap
- docs `disabled/local/network` 访问控制


## 验收 / 完成证据


- 代码：`src/cli/daemon.rs`、`src/cli/observe.rs`、`src/daemon/server.rs`（docs 控制）、`src/core/config/settings.rs`（`DaemonDocsMode`）
- 测试：`tests/db_bootstrap.rs`、`tests/api_server.rs`（docs mode）、`tests/cli_remote.rs`
- 提交：`feat: add daemon status/shutdown`、`feat(daemon): 启动前统一完成数据库初始化`、`feat(cli): 改进 daemon 可观测性和文档访问控制`、`feat(daemon): 支持连接信息并添加本地模式下的文档访问测试`


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
