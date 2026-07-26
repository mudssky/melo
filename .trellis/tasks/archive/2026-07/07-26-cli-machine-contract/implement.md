# 实施：CLI 机器可读契约

## 清单
1. 增加 OutputFormat 与全局 flag 预解析
2. 实现 emit_success / emit_error + exit 映射
3. 替换 `run.rs` / library / playlist / daemon 打印点
4. 收敛重复 envelope decode（可选同 PR，不扩散）
5. 补测：json 成功、daemon_unavailable exit 3、api_error

## 验证命令
```bash
cargo test -q --test cli_remote
cargo test -q --test cli_help
pnpm qa
```

## 风险文件
- `src/cli/run.rs`（大 match）
- `tests/cli_remote.rs` 输出断言

## 回滚
- 恢复 pretty-only 打印；保留 flag 为 no-op 不可取——整 PR 回退
