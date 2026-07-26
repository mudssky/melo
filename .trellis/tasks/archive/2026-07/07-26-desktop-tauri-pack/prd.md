# Tauri 桌面壳打包可用

## 状态
**planning · Wave3 · P3**

## 目标
Web 稳后，`pnpm desktop:dev/build` 产出可连本机 daemon（sidecar 或已有实例）的桌面应用。

## In scope
- 审计 `src-tauri` 与 `scripts/prepare-desktop-sidecar.cjs`
- 默认 baseURL/连接体验与 Web 对齐
- 开发/发布文档与未签名说明
- smoke：窗口 + health（+ 库列表更佳）

## Out of scope
- 应用商店上架与公证流水线完整化
- 重做整套 UI
- 改播放核心语义

## 验收
- [ ] 文档可跟做
- [ ] 能 health 或完成一次播放/库浏览
- [ ] 不破坏纯 Web 路径
