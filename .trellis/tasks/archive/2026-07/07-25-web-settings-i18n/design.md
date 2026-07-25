# WebUI 设置与 i18n — 设计

## 页面
- `/settings`：连接、locale、只读 config、主题占位

## 组件
- `ConnectionForm`：daemon base URL（localStorage `melo.baseUrl`）；测试连接按钮
- `LocaleSwitch`：zh-CN / en；存 localStorage；缺省跟 `navigator.language`
- `ConfigReadonly`：拉 `/api/system/config`，按 section 展示
- `ConnectionBadge`（TopBar 用）：ok/warn/error

## i18n
- 轻量方案：react-i18next 或自建 JSON + Context（**先自建 Context**，文案量小）
- 资源 `web/src/i18n/{en,zh-CN}.json`
- 命名空间：`common.*` `player.*` `library.*` `settings.*`
- 与 CLI `cli.locale` 解耦（Web 独立），但术语一致

## 非目标
- 完整 config.toml 编辑器
- 多主题切换一期（暗色 only）
