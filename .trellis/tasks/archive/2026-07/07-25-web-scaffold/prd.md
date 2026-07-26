# WebUI 脚手架与 API 客户端

## 状态
**planning / post-MVP** — WebUI 切片。技术栈：React + Vite + TS。

## 父级
`07-25-web-frontend` ← `07-25-melo-post-mvp-roadmap`

## 目标
建立可运行的 React/Vite 工程与 daemon API 访问层。

## 依赖
无硬依赖；建议最先做

## In scope
- pnpm 子包 `web/`（或 design 定名）+ Vite React-TS 模板
- 路径别名、环境变量 `VITE_MELO_BASE_URL`
- OpenAPI 生成或手写 typed `apiClient`（ApiResponse 解包）
- AppShell + 空路由 + 错误边界
- Vitest + Testing Library 样例；接入 monorepo qa:ts
- 开发 proxy 到 daemon

## Out of scope
- 业务页面
- 播放逻辑
- 鉴权完整方案

## 验收
- [ ] `pnpm --filter web dev` 可打开壳页面
- [ ] client 能 GET health/system 或等价健康检查
- [ ] web 包测试进 CI/qa 路径

## 备注
- 不实现浏览器本地解码播放  
- 更新：2026-07-25
