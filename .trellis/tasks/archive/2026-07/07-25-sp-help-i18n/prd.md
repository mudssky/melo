# Help I18n

## 状态

**planning / open** — 仅有 design，无对应 implementation plan 与代码落地证据。

迁移日期：2026-07-25

## 目标

为 CLI help 与 TUI help 建立可扩展 i18n 基础设施，首批支持 `zh-CN` / `en` / `ja`。

## 来源

### Specs
- `docs/superpowers/specs/2026-04-11-melo-help-i18n-design.md`

### Plans
- （无）

## 背景

当前帮助文案硬编码在：

- `src/cli/args.rs`（clap about/long_about/examples）
- `src/tui/ui/popup.rs`（TUI help）

问题：只支持英文、文案分散、后续扩展成本高。

## 范围

### In scope
- `melo --help` 与各级子命令 help
- CLI 参数/命令/示例说明
- TUI 帮助弹窗与快捷键提示
- locale 选择、归一化、fallback
- i18n 资源目录与 key 规范
- CLI/TUI help 测试

### Out of scope
- 不本地化命令名/参数名
- 不一次性迁移全部 TUI 普通界面文案
- 不改 API 错误文本、日志、调试文本
- 不支持在线热更新语言包
- 不支持用户自定义语言包

## 产品要求

1. 默认跟随系统环境变量语言
2. 配置文件可覆盖语言
3. locale 归一化与 fallback（如 `zh` → `zh-CN` → `en`）
4. 首批语言：`zh-CN`、`en`、`ja`
5. 资源组织需支持后续扩展到更多 TUI 文案，而不推翻本次设计

## 验收标准

- [ ] CLI help 可按 locale 输出中/英/日
- [ ] TUI help 弹窗与快捷键提示可按 locale 切换
- [ ] 配置覆盖优先于系统 locale
- [ ] 未知 locale 可 fallback 到英文
- [ ] 有自动化测试覆盖 locale 选择与关键 help 文案 key
- [ ] 实现 plan（`implement.md`）与设计（`design.md`）在 start 前补齐

## 依赖 / 备注

- 可独立实现，不阻塞其他已完成能力
- 建议实现时优先抽取 clap help 与 TUI help 的文案 key，避免大爆炸式迁移
