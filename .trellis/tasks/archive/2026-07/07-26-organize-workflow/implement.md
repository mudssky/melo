# 实施：Organize 日常工作流

## 依赖
- 已有 API/domain organize preview/apply（`src/api/library.rs`、`src/domain/library/service.rs`、`src/domain/library/organize/**`）。
- CLI library 子命令（`src/cli/library/**`、`src/cli/args.rs` 本任务枚举块）。
- 文档可链 `docs/` 或 `scripts` 示例；与 `ws-client-library-refresh` 配合看路径刷新（非硬依赖）。

## 步骤
1. 审计 preview/apply 请求响应字段与 CLI 现态；列出缺口（确认旗标、失败数组、help 文案）。
2. 补齐 CLI：preview 打印表格/JSON；apply 无 `--yes` 则 abort；成功/失败计数。
3. 若 apply 失败不透明：domain 收集 per-file error → API schema → OpenAPI。
4. 补集成/单测：临时目录夹具，preview 目标路径，apply 后文件存在且 DB path 更新；冲突/穿越负例。
5. 写操作文档：一条龙（扫库 → preview → 确认 → apply → 再扫/刷新）；危险提示置顶。
6. （可选）Web 只读预览页调用 preview API；无确认不要暴露 apply。
7. `cargo test` 相关 + 若 API 变则 `pnpm docs:api:check`。

## 主要文件
| 路径 | 动作 |
|---|---|
| `src/domain/library/service.rs` | apply 错误汇总等 |
| `src/domain/library/organize/**` | 规则/安全 |
| `src/api/library.rs` | preview/apply 响应 |
| `src/api/docs.rs` | 登记变更 |
| `src/cli/library/run.rs` / `args.rs` | 命令 UX |
| `src/cli/library/**/tests` 或 domain tests | 夹具 |
| `docs/` 或 `scripts/acceptance` 旁注 | 操作文档 |
| `apps/web/...` | 可选只读预览 |

## 验证
```bash
cargo test -p melo --lib organize
# 或更窄 filter
cargo test preview_organize
pnpm docs:api:check   # 仅当 OpenAPI 变
# 手动：
melo library organize preview
melo library organize apply --yes   # 仅在实验库
```

## 风险
- 真库误 apply：文档强调实验目录；默认无 --yes。
- 回滚：文件需用户自行；DB `record_organized_path` 可再扫修复。

## 完成定义
- [x] 文档一条龙可跟做（`docs/organize-workflow.md`）
- [x] apply 前必须 preview 或显式 --yes 策略写清
- [x] 失败有文件级原因（`failed[]` 继续批处理）
- [x] 测试覆盖 preview/apply 冲突与 summary
- [x] 不引入自动定时整理
