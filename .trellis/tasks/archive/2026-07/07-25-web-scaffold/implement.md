# WebUI 脚手架 — 执行计划

## 步骤
1. 加 `pnpm-workspace.yaml`（若无）含 `web`
2. `pnpm create vite` 生成 React-TS 到 `web/`，清理模板
3. 装依赖：react-router、@tanstack/react-query、zustand、lucide-react
4. 写 `tokens.css`、`AppShell.tsx`、`routes.tsx`
5. 写 `api/client.ts` + 类型；健康检查样例 hook `useHealth()`
6. vite proxy `/api` → 127.0.0.1:38123
7. 接入 lint-staged / biome 范围
8. 写 1 个 Vitest 冒烟（AppShell 渲染不崩）

## 验证
```bash
pnpm --filter web dev           # 打开壳页面
pnpm --filter web test
pnpm qa:ts
curl http://127.0.0.1:38123/api/system/health  # daemon 起着时
```

## 完成
- [ ] 壳可访问
- [ ] `useHealth()` 能取到 daemon ok
- [ ] qa:ts 绿
- [ ] PR 合并
