# 类型安全

> 跨 Rust UI/客户端 与 薄 TypeScript 工具层的类型约定。

---

## 概述

| 层级 | 语言 | 类型策略 |
|------|------|----------|
| 产品 UI/CLI/daemon | Rust | 强静态类型、Serde DTO、utoipa schema |
| Dev 工具 | TypeScript（NodeNext） | 严格 `tsconfig.json`、Vitest |
| 配置 | TOML → 类型化 `Settings` | `src/core/config/settings.rs` |

---

## Rust 约定（面向 UI）

- 共享 snapshot 放在 `src/core/model/`（如 `PlayerSnapshot`、TUI browser snapshot），由 API 与 TUI 复用。
- API 响应壳是泛型 `ApiResponse<T>`，带 utoipa `ToSchema`（`src/api/response.rs`）。
- UI 模式优先枚举（`ActiveView`、`FocusArea`、playback mode），避免字符串 UI 状态。
- 公共函数：按 `AGENTS.md` 用中文写 **参数/返回值** 文档注释。

### 序列化边界

- HTTP JSON 走 Serde
- OpenAPI 由 Rust 类型生成（`src/api/docs.rs` → `export_openapi`）
- 不为产品 API 手维护并行 TS 类型（没有产品级 TS 客户端）

---

## TypeScript 约定（仅 tooling）

来自 `tsconfig.json` 的实际开关：

- `strict: true`
- `noUncheckedIndexedAccess: true`
- `exactOptionalPropertyTypes: true`
- `module` / `moduleResolution`：NodeNext
- `types: ["node"]`

脚本多用 `.cjs`，测试可注入选项（`platform`、`spawnSyncImpl` 等）。测试文件：`tests/dev-cli/*.test.ts`。

在没有明确决策前，**不要**把 TS 扩成第二应用层。

---

## 跨平台类型陷阱

- `PathBuf::is_absolute` 依赖宿主 —— 测试必须构造宿主绝对路径（`src/core/config/paths/tests.rs`）。
- Node 的 `path.join` / `path.delimiter` 依赖宿主 —— 实现用宿主 `path` 时，断言也按宿主语义。

---

## 反模式

- 新 TS 工具代码无边界理由地使用 `any`
- 用临时 TS interface 复制 API 模型
- 在新 API handler 里对预期 domain 错误 `unwrap()`（应映射到 `ApiError`）

---

## 真实锚点

- `src/core/model/`
- `src/api/response.rs`、`src/api/docs.rs`
- `tsconfig.json`
- `tests/dev-cli/package-json.test.ts`
- `src/core/config/paths/tests.rs`
