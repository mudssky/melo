# WebUI 设置与界面 i18n

## 状态
**planning / post-MVP** — WebUI 切片。技术栈：React + Vite + TS。

## 父级
`07-25-web-frontend` ← `07-25-melo-post-mvp-roadmap`

## 目标
连接配置、只读/部分可写系统设置、界面语言。

## 依赖
硬依赖 scaffold

## In scope
- daemon base URL 配置（localStorage）
- 展示 `/api/system/config` 公开字段
- locale 切换（zh-CN/en，可跟 cli.locale）
- 连接状态指示

## Out of scope
- 完整 config.toml 可视化编辑器

## 验收
- [ ] 切换 base URL 可连另一 daemon
- [ ] 界面文案可切换语言

## 备注
- 不实现浏览器本地解码播放  
- 更新：2026-07-25
