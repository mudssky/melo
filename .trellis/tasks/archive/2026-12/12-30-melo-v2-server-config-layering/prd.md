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

## 已确认设计方案（2026-12-30 定稿：1A + 2A + 3A + 4A）

1. **配置路径解析与服务端可观测（1A）**：
   - 在 `src/core/config/paths.rs` 统一收敛 `resolve_config_location()`，返回 `{ config_path, source, exists, data_dir, db_path }`（优先级：`MELO_CONFIG_PATH` / `MELO_CONFIG` > `MELO_DATA_DIR/config.toml` > 平台标准 `~/.config/melo/config.toml`）；
   - `Settings` 携带运行时元信息并在 `GET /api/system/config` 与新增 `GET /api/system/runtime-config` 中暴露；
   - `melo config show` 支持 `--server` / `--local`（默认优先探测运行中服务端展示真实生效配置与路径，不可达时回退本机配置并清晰标注路径与来源）。
2. **两层配置真源边界（2A）**：
   - **静态引导配置（`config.toml` / 环境变量）**：`daemon` 绑定端口与 CORS、`auth`、`database.path`、`logging`、`browse_allowed_roots` 以及 `[[library.roots]]`（仅作首次启动种子目录）；
   - **运行态服务端配置（SQLite，热生效且重启持久化，留空回落 `config.toml`，绝不反向改写 `config.toml`）**：
     - `library_roots`：`sync_config_library_roots` 仅补新种子目录，不再用 `max()` 覆写已在数据库中修改的 `read_only`；
     - 新增单行表 `server_runtime_settings`：托管 `default_read_only`、`scan_on_startup`、`scan_interval_minutes`、`scan_concurrency`、`sidecar_priority`，提供 `GET/PUT /api/system/runtime-config` 与一键恢复回落 `config.toml`。
3. **单一只读保护判定真源（3A）**：
   - 新增 `LibraryRepository::resolve_path_read_only(path)` 作为标签写回、Sidecar 打包、Overlay 写回、查重清理的唯一判定入口；
   - 命中已注册 `library_roots` 时以该根目录在 SQLite 中的 `read_only` 为准（消除内存 `settings.library.roots` 二次拦截与全局锁冲突）；未归属任何已注册目录的路径回落运行态 `default_read_only`。
4. **Web 设置页「服务端配置与运行态」卡片（4A）**：
   - 在设置页新增 `ServerConfigPanel`，展示服务端实际加载的 `config_path`（含来源徽章与存在状态）、`data_dir`、`db_path`，支持在线修改运行态开关（热生效），并提供可折叠的脱敏完整生效配置预览。

## Acceptance Criteria

- [x] 确认两层配置边界、单目录 vs 全局只读优先级、以及配置路径发现规则（1A + 2A + 3A + 4A）
- [x] 修复 `sync_config_library_roots` / `upsert_library_root` 重启覆写与 `is_path_under_read_only_root` 内存二次拦截问题，统一全链路只读判定真源
- [x] 落地 SQLite 服务端运行态配置持久化与 API（脱敏展示实际 `config_path` / `data_dir` / `db_path` 与来源），刷新 OpenAPI 与前端类型
- [x] Web 设置页新增「服务端配置与运行态」展示与在线开关管理，优化 CLI `melo config show` 服务端探测与路径提示
- [x] 补齐重启幂等性、只读判定一致性与配置路径解析的单元测试/集成测试，通过 `pnpm qa` 与 `pnpm web:build`
