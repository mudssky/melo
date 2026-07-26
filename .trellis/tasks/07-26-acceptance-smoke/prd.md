# 一键验收冒烟脚本

## 状态
**planning · Wave0 · P1**

## 目标
固定「起 daemon +（可选）web + 最小曲库动作」的可重复冒烟，减少全靠手点。

## In scope
- 脚本（bash 或 node）位于 `scripts/`：健康检查、queue clear/add、playNow 等价 HTTP、skip、mode
- 可用环境变量指定 `MELO_BASE_URL`、测试 song id/路径
- 退出码非 0 表示失败；输出可读
- 文档：如何准备最小音频夹具

## Out of scope
- 完整 E2E 浏览器（Playwright）一期可不做；HTTP 级优先
- 改产品功能

## 验收
- [ ] 文档步骤可在干净环境复现
- [ ] 对本地已运行 daemon 跑通主路径
- [ ] 失败时有明确步骤名
