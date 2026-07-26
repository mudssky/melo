# 类型安全

> **Web** 用严格 TypeScript；**TUI / CLI / daemon** 共用 Rust DTO + OpenAPI 权威契约。  
> CLI 单独打包时仍依赖同一 HTTP envelope，不另起私有协议。

---

## 概述

| 层级 | 语言 | 类型策略 |
|------|------|----------|
| 产品 Web | TypeScript（`apps/web`） | `strict`、路径 `@/*`、Vite `bundler` resolution |
| Daemon / API | Rust | Serde DTO、utoipa、`ApiResponse<T>` |
| TUI / CLI | Rust（同 melo crate，可拆打包） | 复用 core model + `ApiClient`；CLI 不依赖 TUI 类型 |
| Desktop shell | Rust（`src-tauri`） | Tauri commands；少而薄 |
| Dev 工具 | TypeScript（仓库根） | 根 `tsconfig.json` NodeNext + Vitest |

---

## Web TypeScript（`apps/web`）

来自 `apps/web/tsconfig.json` 的实际开关（节选）：

- `strict: true`
- `noUncheckedIndexedAccess: true`
- `exactOptionalPropertyTypes: true`
- `jsx: react-jsx`
- `moduleResolution: bundler`
- `paths`: `@/*` → `src/*`
- 测试文件从主 `include` 排除，由 Vitest 编译

### API 类型

- 手写/维护于 `apps/web/src/api/types.ts`（如 `PlayerSnapshot`、`ApiResponse`）。
- 请求封装：`api/client.ts` 的 `ApiClientError` + 泛型 data 解析。
- **权威仍在 Rust**：改 handler/DTO 后应同步 OpenAPI（`docs:api`）并更新 Web 类型；当前**未**强制 openapi-generator 流水线（deferred）。

### 约定

- 优先 `type` / 明确字段；避免无边界的 `any`。
- 组件 props 显式标注；从 API 来的数据不要靠「猜字段」。
- `import type` 与 `verbatimModuleSyntax` 兼容的写法。

---

## Rust 约定（契约与 TUI）

- 共享 snapshot：`src/core/model/`（API 与 TUI 复用）。
- 响应壳：`ApiResponse<T>` + utoipa（`src/api/response.rs`、`src/api/docs.rs`）。
- 公共函数：按 `AGENTS.md` 中文写参数/返回值文档注释。
- 序列化边界：HTTP JSON = Serde；OpenAPI 由 Rust 类型导出。

---

## 根目录工具 TypeScript

- 根 `tsconfig.json`：`strict`、`NodeNext`、偏脚本与 `tests/dev-cli`。
- 与 `apps/web` **两套 TS 工程**；改工具脚本不要假设 `@/` 别名可用。

---

## 跨平台类型陷阱

- Rust `PathBuf::is_absolute` 依赖宿主 —— 测试构造宿主绝对路径。
- Node `path` 依赖宿主 —— 断言按宿主语义。
- Tauri / Vite：`base` 在桌面打包为 `./`，类型与资源 URL 不要写死绝对站点根路径逻辑而不测 desktop。

---

## 反模式

- Web 与 Rust 字段名长期分叉（一边 snake_case JSON 一边未映射）
- 新 TS 业务代码随意 `any` / 断言糊弄
- 只改 Web 类型、不改 daemon 也不跑 API 兼容
- 在 `src-tauri` 复制一套与 `apps/web` 冲突的业务 DTO 层

---

## 真实锚点

- `apps/web/tsconfig.json`
- `apps/web/src/api/types.ts`、`apps/web/src/api/client.ts`
- `src/core/model/`
- `src/api/response.rs`、`src/api/docs.rs`
- 根 `tsconfig.json`、`tests/dev-cli/`
