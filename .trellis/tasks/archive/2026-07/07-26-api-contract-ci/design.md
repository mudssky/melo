# 设计：API 契约门禁

## 现状
- 生成：`pnpm docs:api` → `export_openapi` → `docs/openapi/melo.openapi.json`
- 检查：`scripts/api-docs/check-openapi.cjs`
- `pnpm verify` = `qa && docs:api:check`，但 **`pnpm qa` 本身不含 check**

## 方案
**推荐 A**：`qa` 增加契约步骤（或 `qa:docs` 并入 concurrently）。  
**备选 B**：保持 qa 不变，husky pre-commit 对 `src/api/**` 跑 check。  

选 A 更不易漏；若 qa 时长敏感可用 B + 文档。

## 实现注意
- check 应稳定、可在无网络环境跑
- openapi 提交进 git，避免只改二进制未更新 JSON
- `src/api/docs.rs` 为登记唯一源

## 非目标
不引入第二套 swagger 工具链。
