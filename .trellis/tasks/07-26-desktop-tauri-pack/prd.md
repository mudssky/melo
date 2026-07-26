# Tauri 桌面壳打包可用

## 状态
**planning · Wave3 · P3**

## 目标
在 Web 稳后，使 `pnpm desktop:dev/build` 产出可连本机 daemon（或 sidecar）的桌面应用。

## In scope
- 审计 `src-tauri` 与 `scripts/prepare-desktop-sidecar.cjs`
- 默认 baseURL/连接体验
- 开发/发布文档
- 基本 smoke：窗口打开 + health

## Out of scope
- 应用商店上架
- 重做整套 UI（复用 Web）

## 验收
- [ ] 文档可跟做打出包
- [ ] 能完成一次播放或至少 health+库列表
- [ ] 不破坏纯 Web 路径
