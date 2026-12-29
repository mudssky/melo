# Melo 项目开发约束

- 公共函数与复杂逻辑使用中文注释，说明设计意图、关键约束与 `# 参数` / `# 返回值`。
- 修改代码提交前必须运行 `pnpm qa`（format + lint + test + docs:api:check）；改动 HTTP 路由或 DTO 时先运行 `pnpm docs:api` 刷新 `docs/openapi/melo.openapi.json`。
- 音频文件即元数据/封面/歌词真源：涉及文件写回必须走原子写回与只读保护校验；严禁直接修改用户真实曲库原文件，测试必须复制样本到临时目录。
- 创建 git worktree 统一放在 `~/.worktrees`；Windows 环境脚本与命令统一使用 `pwsh`。

## Rust 测试规范

- 单元测试禁止内联在源码文件底部，源码只留一行 `#[cfg(test)] mod tests;`，测试代码放入同名目录 `<module>/tests.rs`。
- 集成测试放在 `tests/` 下，优先并入统一集成测试入口以减少重复链接开销。
