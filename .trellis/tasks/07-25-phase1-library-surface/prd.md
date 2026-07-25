# Library 管理面补齐

## 背景与目标

一期设计 §3.3 / §10.4 / §9.2 要求完整的 library CLI 与 HTTP 面。
当前 `Command::Library` 是 **裸命令**（无子命令），`/api/library/*` 路由 **完全缺失**。
domain 层 `LibraryService` 与 `repository` 已有 scan/list/search/organize 实现，缺的是 CLI/API 暴露层。

## 现状证据

- `src/cli/args.rs:177` — `Library` 是无 subcommand 的裸 variant
- `src/cli/run.rs` — 无 `Command::Library` 分支
- `src/daemon/server.rs:19` — router 无 `/api/library/*` 路由
- `src/api/` — 无 `library.rs` 模块
- `src/domain/library/service.rs` — 已有 `scan_paths / list_songs / preview_organize / apply_organize / track_content`
- `src/domain/library/repository.rs:497` — 已有 `count_by_query / list_by_query`（smart search 基础）
- `tests/library_scan.rs`、`tests/library_search.rs`、`tests/organize_rules.rs` — domain 已测，API/CLI 未测

## 范围

### In scope

#### CLI（`src/cli/args.rs` 新增 `LibraryCommand` enum）

```bash
melo library scan <path>              # 触发 daemon 扫描
melo library list                     # 列出全部 songs（分页）
melo library search <query>           # SmartQuery 自由文本/字段
melo library show <id>                # 单曲详情
melo library stats                    # 库统计（song/album/artist 数）
melo library organize --preview       # 预览（默认）
melo library organize --apply         # 执行
melo library organize --song <id>     # 单曲维度
```

#### HTTP（`src/api/library.rs` 新建）

对齐一期设计 §10.4：

- `POST /api/library/scan`
- `GET /api/library/songs`（分页）
- `GET /api/library/songs/:id`
- `GET /api/library/artists`
- `GET /api/library/albums`
- `GET /api/library/search?query=...`
- `GET /api/library/stats`
- `POST /api/library/organize/preview`
- `POST /api/library/organize/apply`
- `GET /api/library/songs/:id/lyrics`
- `GET /api/library/artwork/:owner_kind/:owner_id`

### Out of scope

- 不改 domain service / repository 已有逻辑（只接面）
- 不做 online lyrics 抓取（一期 §14.2）
- 不做 LRC 结构化入库（一期 §6.1）
- 不改数据库 schema

## 验收标准

- [ ] `melo library scan <path>` 能触发 daemon 扫描并返回进度
- [ ] `melo library list/search/show/stats` 输出结构化结果
- [ ] `melo library organize --preview/--apply` 与现有 domain 行为一致
- [ ] 所有 `/api/library/*` 路由返回 `ApiResponse<T>` 并登记 OpenApi
- [ ] `tests/library_api.rs` 覆盖 scan/list/search/show/stats/organize/lyrics/artwork
- [ ] `tests/cli_library.rs` 覆盖 CLI 到 HTTP 的映射
- [ ] `pnpm qa` 通过

## 并行边界（own_files / read_only）

- **own**: `src/api/library.rs`、`src/cli/library/`、`tests/library_api.rs`、`tests/cli_library.rs`
- **own（区块）**: `src/cli/args.rs::LibraryCommand`、`src/daemon/server.rs` 的 `/api/library/*` route 块、`src/api/docs.rs` library paths
- **read_only**: `src/domain/library/*`、`src/core/model/*`

## 来源

- 一期设计：`docs/superpowers/specs/2026-04-09-melo-design.md` §3.3 §9.2 §10.4
- 父任务：`07-25-melo-phase1-design-gaps`
- 迁移日期：2026-07-25
