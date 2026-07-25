# Help I18n — 执行计划

## 前置

- [ ] 用户批准本 design（brainstorm gate）

## 检查清单

### Task 1: i18n 基础设施
- [ ] 新建 `src/core/i18n/{mod.rs,loader.rs}`
- [ ] locale 解析（env + config + 归一化 + fallback）
- [ ] 新建 `locales/en.toml`（从现有 clap about 抽取）
- [ ] `tests/i18n_loader.rs` 覆盖解析与 fallback

### Task 2: CLI help 接入
- [ ] `src/cli/args.rs` 改 about 为 `t!()` 或运行时查表
- [ ] 新建 `src/cli/help.rs` 动态渲染
- [ ] `locales/zh-CN.toml` 补全
- [ ] `tests/cli_help_i18n.rs` 覆盖中英 help

### Task 3: TUI help 接入
- [ ] `src/tui/ui/popup.rs` 文案走 i18n
- [ ] `locales/{en,zh-CN}.toml` 补 tui.help.* key
- [ ] `tests/tui_help_i18n.rs` 覆盖

### Task 4: ja 语言包
- [ ] `locales/ja.toml`（可后续补，一期要求支持但翻译可滞后）

### Task 5: 收尾
- [ ] `pnpm qa` 通过
- [ ] `config.example.toml` 加 `cli.locale` 注释
- [ ] 文档更新

## 验证命令

```bash
LANG=zh_CN cargo test --test cli_help_i18n
LANG=en cargo test --test cli_help_i18n
cargo test --test i18n_loader
pnpm qa
```

## 风险点

- clap derive 的 about 是静态字符串，动态化需用 `clap::Command::about` 运行时覆盖或自定义 `CommandFactory`
- 翻译完整性：ja 可滞后，但 fallback 链必须保证不 panic
- 测试需控制 `LANG` 环境变量，确保隔离
