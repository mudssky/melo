# Implement: 前端/桌面 Trellis 规范刷新

## 执行顺序

### 1. Frontend index 与目录

- [ ] 重写 `frontend/index.md`（多客户端总览、索引表、检查清单、如何更新）
- [ ] 重写 `frontend/directory-structure.md`（apps/web 树、src-tauri、TUI/CLI、组织规则）

### 2. Web 主线子指南

- [ ] `component-guidelines.md`：React feature/components/CSS Modules；TUI 附录
- [ ] `hook-guidelines.md`：真实 hooks + React Query；去掉「禁止 useX」
- [ ] `state-management.md`：daemon + RQ + Zustand + TUI App
- [ ] `type-safety.md`：apps/web TS 为产品层；Rust DTO 权威；tooling TS 次之
- [ ] `quality-guidelines.md`：web vitest/RTL、qa 脚本、desktop:check；TUI 保留

### 3. Backend 边界声明

- [ ] 更新 `backend/directory-structure.md` 开头与「相关顶层」
- [ ] 若 `backend/index.md` 仍暗示无 Web，改一句交叉引用

### 4. 自检

- [ ] `rg` 扫描 `.trellis/spec` 过时断言（无 Web SPA / 禁止 React / Web 不存在 等）
- [ ] 抽查锚点路径仍存在（`test -f` 或 glob）
- [ ] 通读 AC1–AC6

### 5. 任务收尾

- [ ] `task.py finish` + `archive 00-bootstrap-guidelines`（若仍 active）
- [ ] 本任务 quality 自检后 finish + archive
- [ ] 按需 journal 一行；分批 commit：`docs(trellis): …` / `chore(task): …`

## 验证命令

```bash
# 过时断言（期望无业务误导命中）
rg -n "没有 Web SPA|Web React/Vue/Next|禁止 React|没有 React|产品 UI 不是 React|为不存在的 React" .trellis/spec || true

# 锚点抽样
test -f apps/web/src/main.tsx
test -f apps/web/src/stores/playbackStore.ts
test -f src-tauri/src/lib.rs
test -f src/tui/app.rs

# 本任务不强制；仅当误改代码时
# pnpm qa
```

## 风险文件

| 路径 | 风险 |
|------|------|
| 全部 `frontend/*.md` | 写理想而非现状 → agent 生成异味代码 |
| `backend/directory-structure.md` | 误写成 Cargo workspace members |
| bootstrap archive | 未确认内容已被取代就归档 |

## 回滚点

1. 仅 spec 未 commit：git checkout 文件  
2. 已 commit：revert docs commit  
3. bootstrap 已 archive：从 `tasks/archive/` 或 git 历史恢复目录（少见）

## 明确不做

- 不改 `apps/web` / `src-tauri` / melo `src/`
- 不扩写 guides 全文
- 不自动生成 OpenAPI TS 客户端
