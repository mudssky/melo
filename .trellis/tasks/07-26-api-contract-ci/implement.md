# 实施：API 契约门禁

## 步骤
1. `pnpm docs:api && pnpm docs:api:check`，记录失败。
2. 补 `docs.rs` 路径与 schema（skip/select 等）。
3. 改 `package.json` scripts（qa 或 husky）。
4. 跑全量 `pnpm qa` / `verify`。
5. 若有前端手写类型，核对与 openapi 关键字段名。

## 文件
- `package.json`
- `src/api/docs.rs`
- `docs/openapi/melo.openapi.json`
- `scripts/api-docs/check-openapi.cjs`
- 可选 `.husky/*`、`README`/`AGENTS` 片段

## 完成定义
冷克隆按文档跑一次 check 必过；合并播放 API 时 check 会拦漏登。
