# API 契约同步与 CI 门禁

## 状态
**planning · Wave0 · P1**

## 目标
消除「handler 已加、OpenAPI/前端类型滞后」；让契约检查成为日常门禁而非可选 `verify` 末步被遗忘。

## In scope
- 审计 `skip-next/prev`、`queue/select` 等是否已进 utoipa/`docs.rs` 与 `docs/openapi/melo.openapi.json`
- 决定门禁策略：`pnpm qa` 串联 `docs:api:check`，或文档+husky 强制 `verify`（推荐 **qa 包含或 qa 后必跑 check**，以改动最小且有效为准）
- 修复 check 失败的导出/漂移
- 简短贡献说明：改路由必须 `pnpm docs:api`

## Out of scope
- 重写 API envelope
- 生成 TypeScript client 大升级（可记后续）

## 验收
- [ ] `pnpm docs:api:check` 绿
- [ ] 新播放路由出现在 openapi JSON
- [ ] 门禁路径写进 README 或 AGENTS/贡献片段且可执行
- [ ] `pnpm qa` 或约定的 verify 流程在 CI/本地提交前覆盖契约
