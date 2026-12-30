# 服务端配置分层、运行态持久化与配置路径解析优化

## Goal

厘清 `config.toml`（静态引导配置）与 SQLite（运行态服务端配置）的真源边界，彻底解决「UI 解锁曲库只读后重启又被锁回」「SQLite 已解锁但内存 `config.toml` 二次拦截」「全局 `library.read_only` 与单目录权限冲突」以及「服务端与本机 CLI 配置路径割裂、前端不可见」等系统性配置问题。

## 现存问题与根因记录（2026-12-30 排查）

1. **重启覆写 UI 解锁状态**：
   - `src/domain/library/repository/roots.rs` 的 `upsert_library_root` 在启动同步 `from_config = true` 时，对 `name` / `enabled` 尊重数据库现有值，但对 `read_only` 使用了 `max(library_roots.read_only, excluded.read_only)`；
   - 导致在 UI 点「解锁写回」将 SQLite 改为 `0` 后，每次 daemon 重启都会被 `config.toml` 里的 `read_only = true` 强行覆写回 `1`。
2. **内存配置二次拦截**：
   - `is_path_under_read_only_root` 在读取 SQLite 后，又无条件拼接了 `settings.library.roots` 中 `read_only = true` 的内存配置路径；导致即便未重启、数据库已解锁，标签写回/Sidecar 打包等写操作仍被内存旧值拒绝。
3. **全局 `library.read_only` 与单目录解锁语义冲突**：
   - `src/domain/library/service.rs` 的 `check_writable` 直接检查静态 `settings.library.read_only`，而 `fingerprint.rs` 的查重清理则按 `COALESCE(lr.read_only, settings.library.read_only)` 判断，两处口径不完全一致，且前端无法感知/调整全局只读开关。
4. **配置路径解析与服务端可观测性不足**：
   - 服务端在 systemd 下通常注入 `MELO_DATA_DIR=/mnt/data/native_data/melo` 读取 `<data_dir>/config.toml`，而本机终端直接运行 `melo config show` 或 CLI 时会落到 `~/.config/melo/config.toml`，两边配置路径割裂；
   - Web 设置页缺乏「服务端生效配置摘要」（实际加载的 `config_path`、`data_dir`、`db_path`、配置来源与运行态开关），排查配置问题不直观。

## 拟定设计方向（开工前讨论确认）

1. **两层配置真源契约**：
   - **引导级静态配置（`config.toml` / 环境变量）**：负责进程启动前必须确定的参数（监听地址 `bind`、数据目录 `MELO_DATA_DIR`、数据库路径、鉴权密钥、初始种子曲库目录与默认保护策略）；
   - **运行态服务端配置（SQLite）**：负责可在 Web/CLI 在线调整且重启持久化的服务端参数（全局默认只读保护开关、各曲库目录的 `read_only` / `enabled` / `name`、自动扫描策略等）；启动时 `config.toml` 仅作为首次种子，不再覆写已在 SQLite 中持久化修改过的运行态状态。
2. **统一只读保护判定真源**：
   - 抽离单一的只读判定服务/方法供标签写回、Sidecar 打包、Overlay 写回、跨格式查重清理共用；明确单目录显式解锁与全局默认只读开关之间的优先级，并在 UI 清晰提示生效来源。
3. **配置路径解析与服务端配置面板**：
   - 优化配置路径解析与发现机制（明确环境变量、数据目录与用户默认配置目录优先级，并在 CLI/日志打印实际生效的 `config_path`）；
   - 后端新增服务端生效配置查询与运行态配置更新 API（严格脱敏 Token/密钥），前端「设置」页增加「服务端配置」卡片展示生效路径/来源并支持在线修改运行态开关。

## Acceptance Criteria

- [ ] 确认两层配置边界、单目录 vs 全局只读优先级、以及配置路径发现规则
- [ ] 修复 `sync_config_library_roots` / `upsert_library_root` 重启覆写与 `is_path_under_read_only_root` 内存二次拦截问题，统一全链路只读判定真源
- [ ] 落地 SQLite 服务端运行态配置持久化与 API（脱敏展示实际 `config_path` / `data_dir` / `db_path` 与来源），刷新 OpenAPI 与前端类型
- [ ] Web 设置页新增「服务端配置」展示与运行态开关管理，优化 CLI `config` 路径提示
- [ ] 补齐重启幂等性、只读判定一致性与配置路径解析的单元测试/集成测试，通过 `pnpm qa`
