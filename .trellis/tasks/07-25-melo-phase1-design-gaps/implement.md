# 一期设计缺口收敛 — 执行计划

## 执行顺序（建议）

1. **library-surface**（P1，后端基础，被 playlist/tui 依赖）
2. **playlist-surface**（P1，依赖 library 的 search/show）
3. **control-plane-gaps**（P2，独立，可与 1/2 并行）
4. **tui-multi-view**（P2，依赖 1/2 的 API，最后做）

## 并行批次

### 批次 A（可同时启动）

- `phase1-library-surface`
- `phase1-control-plane-gaps`

两者 own_files 不重叠，args.rs 分别改 `LibraryCommand` 和 `ConfigCommand`/`QueueCommand::Add`/`PlayerCommand::Seek`。

### 批次 B（A 合并后启动）

- `phase1-playlist-surface`（依赖 library 的 search/show API）
- `phase1-tui-multi-view` 可先搭视图骨架（mock 数据），等 B 后端 API 合并后接真实数据

## 验证命令

```bash
# 每个子任务 PR 合并前
pnpm qa                    # format + lint + test
cargo test --test <name>   # 子任务专属集成测试
cargo check                # 编译
```

## 回滚点

- 每个子任务一个 PR，revert 不影响其他
- 父任务不直接改代码，无需单独回滚

## 风险

- `src/cli/args.rs` 多任务触碰：用文件级 rebase + enum variant 区块归属约定
- OpenApi paths 列表冲突：各任务追加自己条目，不改他人
