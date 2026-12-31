# CLI 自动发现本机运行中的 Daemon 并修复封面统计超时与 404 诊断

## Background

当 `melo daemon run` 通过 systemd / Docker / 自定义端口或 `MELO_DATA_DIR` 部署在本机非默认地址（如非 `127.0.0.1:38123` 且开启 Bearer Token 鉴权）时，普通终端直接运行 `melo <subcommand>` 存在三个痛点：

1. **CLI 不知道现役 Daemon 部署在哪里**：未手动导出 `MELO_BASE_URL` / `MELO_API_TOKEN` 时，CLI 仍默认连 `127.0.0.1:38123`——若端口被旧版进程占用会直接 404，若未被占用甚至会自动拉起一个连着默认空库的新副本。
2. **大曲库维护命令超时**：`melo library covers stats`（默认 `backfill_metadata=true`）与 `melo library covers compress` 在数千首存量曲库上耗时较长，使用默认短超时 HTTP 客户端容易误超时。
3. **404 / 版本不匹配报错晦涩**：目标 Daemon 返回空体 404 时，CLI 仅输出 `EOF while parsing a value at line 1 column 0`，未提示实际请求的 `base_url` 及可能连到了旧版本 Daemon。

## Goal

1. **Daemon 运行态全局自动发现（零额外配置）**：
   - `melo daemon run` 成功绑定监听后，在用户级固定发现位置（如 `dirs::state_dir()/melo/daemon-runtime.json` 或 `dirs::config_dir()/melo/daemon-runtime.json`，Unix 权限强制 `0600`）原子写入当前现役实例的运行态元数据：
     - `pid`、`version`、`base_url`（将 `0.0.0.0` / `::` 规范化为 `127.0.0.1` / `[::1]`，显式非通配绑定地址则原样保留）、`data_dir`、`auth_enabled`、`started_at`；
     - 若开启鉴权，由 Daemon 生成或写入仅当前用户可读（`0600`）的本机连接凭据（或支持同用户免手配读取），严禁写入日志、API 响应或公共配置；
     - Daemon 优雅退出时仅清理属于自身 `pid` 的记录（防止误删新重启实例的记录）。
   - `melo` CLI 连接目标解析遵循明确优先级：
     1. 显式命令行参数 / 环境变量（`MELO_BASE_URL`、`MELO_API_TOKEN`）；
     2. 读取本机 `daemon-runtime.json` 并探活 `/api/health`（验证存活且可达则直接复用该现役实例，不再拉起第二个默认端口副本；若记录已失效则自动忽略）；
     3. 本地配置文件与默认 `127.0.0.1:38123` 按需自动拉起逻辑。
   - 测试隔离：在 `#[cfg(test)]` 或临时测试环境（`MELO_DISABLE_RUNTIME_DISCOVERY=1` 或测试构造函数）下绝不污染宿主用户目录的全局发现文件。

2. **修复封面统计与压缩 CLI 超时**：
   - `melo library covers stats`（尤其是 `backfill_metadata=true`）与 `melo library covers compress` 使用长超时 HTTP 客户端（例如 600s 或无短超时，对齐扫描/批量重任务），避免大曲库回填或批量压缩误中断。

3. **提升 CLI HTTP 错误诊断可读性**：
   - `DaemonClient` 在遇到 HTTP 404（含空响应体）、401 或传输错误时，错误信息与 `hint` 明确携带实际请求的 `base_url`；
   - 若收到 404，提示用户可能连到了旧版 Daemon（可对比 `melo --version` 与目标 `/api/health` 版本）或确认当前目标地址是否正确，不再仅输出 JSON 解析 `EOF`。

## Acceptance Criteria

- [x] `melo daemon run` 启动后原子写入 `0600` 权限的本机运行态发现文件（记录 `pid`、`version`、`base_url`、`data_dir`、本机同用户凭据），优雅停机时按 `pid` 匹配安全清理；测试环境隔离不污染宿主目录。
- [x] `melo` CLI 未设置 `MELO_BASE_URL` / `MELO_API_TOKEN` 时，自动发现并直连本机正在运行的自定义端口 + 鉴权 Daemon，不再误连 `127.0.0.1:38123` 或拉起空库副本；显式 `MELO_BASE_URL` 仍具有最高优先级。
- [x] `melo library covers stats` 与 `melo library covers compress` 使用长超时客户端（修复 `observe_read_only_daemon` 误把 500ms 探活客户端直接返回给所有只读命令的问题），大曲库首次回填与批量压缩不再因客户端短超时失败。
- [x] CLI 收到 HTTP 404 / 空响应体 / 401 / 传输失败时返回包含目标 `base_url` 与排查提示的结构化错误，不再裸报 `EOF while parsing a value`。
- [x] 覆盖单元与集成测试（发现文件读写与 stale 失效回退、显式 env 优先级、650ms 慢只读接口与 404 友好提示），全量 `cargo test` 与 `cargo clippy --tests -- -D warnings` 及本机部署实测通过。
