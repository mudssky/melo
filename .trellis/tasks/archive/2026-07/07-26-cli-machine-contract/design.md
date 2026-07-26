# 设计：CLI 机器可读契约

## 边界
- 改：`src/cli/global_flags.rs`、`args.rs`（全局 format）、新建 `src/cli/output.rs`（或类似）、`run.rs` 与子命令 run 的打印路径、`main`/错误出口
- 不改：domain 播放逻辑

## 输出策略
1. 引入 `OutputFormat { Json, Pretty, Human }`
2. 业务命令：Json/Pretty → serde；Human 保留少数 daemon 人话路径
3. 错误：统一走 `emit_error` → 进程 exit code 映射
4. `observe::print_unavailable` 改为 envelope 友好

## 兼容
- 默认若现网脚本依赖 pretty：可默认 Pretty，Agent 显式 `--format json`
- 或默认 Json 并在 PRD 验收写迁移一句；实现时选**破坏更小**者并在 implement 锁定

## 验证
- 单元：format 解析、exit 映射
- 集成：`cli_remote` 不可用/api_error 路径
