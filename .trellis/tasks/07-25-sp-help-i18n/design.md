# Help I18n — 技术设计

## 方案选择（源自 superpowers design §3）

一期 design 评估了 3 个方案，推荐 **方案 B：clap 动态 help + i18n 资源**。

### 选定方案

- 抽取 clap `about/long_about/help` 文案到 i18n key
- 运行时按 locale 从资源文件加载
- TUI help popup 同样走 i18n
- 不本地化命令名/参数名（保持脚本兼容）

### 资源组织

```
locales/
  en.toml          # 英文（fallback）
  zh-CN.toml       # 简体中文
  ja.toml          # 日文
```

key 规范：`cli.<command>.about` / `cli.<command>.<sub>.about` / `tui.help.<section>.<key>`

### locale 解析优先级

1. 配置文件 `cli.locale`（显式覆盖）
2. `LANG` / `LC_ALL` 环境变量
3. 默认 `en`

归一化：`zh` / `zh_CN` / `zh-Hans` → `zh-CN`

### crate 选型

- i18n：`rust-i18n` 或自建轻量 loader（一期文案量小，倾向自建）
- TOML 读取：复用现有 `config` crate

## 模块改动（预估）

```
src/core/i18n/              # 新建
  mod.rs                    # locale 解析 + loader
  loader.rs
locales/                    # 新建资源目录
  en.toml
  zh-CN.toml
  ja.toml
src/cli/args.rs             # 改：about 改为运行时查 i18n
src/cli/help.rs             # 新建：动态 help 渲染
src/tui/ui/popup.rs         # 改：help 文案走 i18n
```

## 兼容性

- 命令名、参数名、子命令名不变（脚本兼容）
- 缺失 key fallback 到 en
- 配置无 `cli.locale` 时跟随系统

## 回滚

独立 PR，revert 即恢复英文硬编码。
