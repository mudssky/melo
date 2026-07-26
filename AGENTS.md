- 默认用简体中文回复（除非我明确要求英文/其他语言）。
- 代码/命令/报错信息保留原样，不要翻译代码块内容。
- 需要查官方文档或库用法时，使用 `context7` tools。
- 写代码时，请用中文写注释。重点解释复杂的业务逻辑和设计意图，不要解释显而易见的语法，所有函数都需要包含标准的参数和返回值说明。
- 创建 git worktree 时，在 `~/.worktrees` 目录下创建
- 如果修改了代码，提交代码前执行 pnpm qa（format + lint + test + docs:api:check） 修复出现的问题；改 HTTP 路由/DTO 须先 `pnpm docs:api` 更新 `docs/openapi/melo.openapi.json`
- 使用pwsh代替powershell

## Rust测试规范

- 单元测试**不要写在源码文件底部**，从一开始就拆分到独立文件中
- 源码文件中只保留一行声明：`#[cfg(test)] mod tests;`
- 测试代码放在同名目录下的 `tests.rs` 中

```text
src/
├── calculator.rs           # 纯业务逻辑
└── calculator/
    └── tests.rs            # 单元测试（可访问私有函数
```

单元测试（src/**/tests.rs）：测试内部逻辑，包括私有函数
集成测试（tests/目录）：测试公开 API，模拟外部调用者
保持源码文件的 Git 历史干净，不混入测试变更
