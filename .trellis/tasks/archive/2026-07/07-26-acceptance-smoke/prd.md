# 一键验收冒烟脚本

## 状态
**planning · Wave0 · P1**

## 目标
固定「已运行 daemon + 最小曲库」的可重复 HTTP 冒烟，减少全靠手点；与组件单测分工明确。

## In scope
- `scripts/acceptance/`：health、queue clear/add、select、skip-next、mode、status
- 环境变量：`MELO_BASE_URL`、`MELO_SONG_ID`（及可选第二 id）
- 退出码非 0 = 失败；逐步 STEP 日志
- 夹具与 loopback 安全说明文档

## Out of scope
- Playwright / 完整浏览器 E2E
- 改产品功能或 OpenAPI 形状
- 强制外放 `player/play`（默认安静）

## 依赖
- Wave0 hardening + api-contract 路径稳定
- 本机 daemon + 已入库 song

## 验收
- [ ] 文档步骤可在干净环境复现夹具准备
- [ ] 对本地已运行 daemon 跑通主路径
- [ ] 失败时有明确步骤名与非 0 退出码
- [ ] 默认不打非 loopback
