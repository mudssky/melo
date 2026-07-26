# 一期设计缺口收敛 — 技术设计

## 架构定位

本父任务不引入新架构，只把一期设计已承诺但代码缺失的面补齐。
所有子任务遵循现有 `daemon + client` 架构与 `ApiResponse<T>` 统一响应壳。

## 数据流

```
CLI (clap)  ──> HttpClient ──> daemon HTTP (axum) ──> domain service ──> SeaORM repository ──> SQLite
TUI (ratatui) ──> WS/HTTP ──> daemon ──> domain service
```

新增面全部走现有链路，不新增进程、不新增持久化层。

## 跨子任务接口契约

### 1. 统一响应壳（已存在，强制复用）

```rust
// src/api/response.rs
pub struct ApiResponse<T> { pub code: i32, pub msg: String, pub data: Option<T> }
```

所有新增 HTTP handler 必须返回 `ApiResponse<T>`，错误走 `MeloError → ApiResponse` 映射。

### 2. 错误码（一期设计 §11）

新增 handler 复用已有错误码，必要时补充：
`song_not_found`、`playlist_not_found`、`playlist_conflict`、`invalid_query`、`invalid_template`。

### 3. OpenApi 文档

每个新 handler 加 `#[utoipa::path]`，并在 `src/api/docs.rs::MeloOpenApi` 的 `paths(...)` 追加。

## 并行安全设计

### 文件所有权矩阵

| 文件 | 拥有者 | 其他任务行为 |
|---|---|---|
| `src/api/library.rs`（新建） | library-surface | 只读 |
| `src/api/playlist.rs` | playlist-surface | 只读 |
| `src/api/system.rs` | control-plane-gaps | 只读（library/playlist 不碰） |
| `src/api/player.rs::seek` | control-plane-gaps | 其余 handler 只读 |
| `src/cli/args.rs` | 分块拥有 | 见 prd 共享约定 |
| `src/daemon/server.rs` | 分前缀拥有 | 各加各的 route |
| `src/tui/view/*`（新建） | tui-multi-view | 只读 |

### worktree 并行模型

```
main ────────────────────────────────────────
   ├── ~/.worktrees/phase1-library-surface   (branch: phase1/library-surface)
   ├── ~/.worktrees/phase1-playlist-surface  (branch: phase1/playlist-surface)
   ├── ~/.worktrees/phase1-control-plane     (branch: phase1/control-plane)
   └── ~/.worktrees/phase1-tui-multi-view    (branch: phase1/tui-multi-view)
```

合并策略：每个子任务 PR 独立 review，按 library → playlist → control → tui 顺序合并，
后续 PR rebase onto 已合并主干。

## 兼容性

- 所有新增 CLI 子命令必须保持现有命令行为不变（向后兼容）
- 新增 API 路由不影响现有路由
- 数据库 schema 不变（一期表已齐全，只补读写面）

## 回滚

每个子任务独立 PR，回滚即 revert 单个 PR，不影响其他子任务。
