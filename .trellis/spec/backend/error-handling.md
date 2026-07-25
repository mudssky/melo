# 错误处理

> Melo 如何把内部失败映射到 CLI / HTTP 客户端。

---

## 概述

两层结构：

| 层级 | 类型 | 位置 |
|------|------|------|
| Domain / core | `MeloError` + `MeloResult<T>` | `src/core/error.rs` |
| HTTP API | `ApiError` → `ApiResponse` 响应壳 | `src/api/error.rs`、`src/api/response.rs` |

当前 `MeloError` 有意保持精简：

```rust
// src/core/error.rs
pub enum MeloError {
    Message(String),
}
pub type MeloResult<T> = Result<T, MeloError>;
```

多数 domain 失败仍是字符串形态。HTTP 映射会把已知消息特判成稳定业务码。

---

## 错误类型

### Core

- **`MeloError::Message`**：兜底类型；在 repository/service 边界广泛使用。
- 库代码优先返回 `MeloResult`，避免 panic（引入响应壳时已尽量去掉 handler 中的 unwrap）。

### HTTP

```rust
// src/api/error.rs
pub struct ApiError {
    pub status: StatusCode,
    pub code: i32,   // 稳定业务码
    pub msg: String, // 对调用方稳定的文案/令牌
}
```

代码中的构造方式：

- `invalid_request` → 400 / code `1001`
- `unsupported_target` → 400 / code `1302`
- `internal` → 500 / code `1599`
- 以及 `From<MeloError>` 中对已知消息的特判（`unsupported_open_format`、`open_target_empty`、`queue index out of range` 等）

### 响应壳

```rust
// src/api/response.rs
pub struct ApiResponse<T> {
    pub code: i32,          // 0 = 成功
    pub msg: String,        // 成功时为 "ok"
    pub data: Option<T>,
}
```

- 成功：`ApiResponse::ok(data)` 或 `ok_empty()`
- 失败：`ApiError` 实现 `IntoResponse`，仍返回同一 envelope 形状

---

## 错误处理模式

1. **Domain** 返回 `MeloResult` / `MeloError::Message("stable_or_debug_text")`。
2. **API handler** 通过 `?` / `ApiError::from` 转换，返回 `Result<Json<ApiResponse<_>>, ApiError>` 一类流程。
3. **CLI 客户端**（`src/cli/client.rs`）解包 envelope，把 `msg` / code 展示给用户。
4. **只读观察类命令**（`src/cli/observe.rs`）在 daemon 不可用时隐藏原始传输噪声——优先提示「启动 daemon」之类，而不是直接 dump `api_error`（见 `tests/cli_remote.rs`）。

### 记录错误

- 使用带组件上下文的 `tracing` 事件（见日志规范）。
- 不要在 info 日志中记录密钥，也不要无必要地打印完整用户曲库路径。

---

## API 错误响应

对 CLI/TUI/OpenAPI 客户端的契约：

| 字段 | 成功 | 失败 |
|------|------|------|
| `code` | `0` | 非零业务码 |
| `msg` | `"ok"` | 稳定 token / 消息 |
| `data` | `Some(T)` 或 `None` | 通常为 `None` |

覆盖示例：

- `tests/api_server.rs` — envelope 与错误码
- `tests/cli_remote.rs` — CLI 解包 / 友好失败
- OpenAPI schema：`src/api/docs.rs`

---

## 反模式

- 新接口返回不带 `ApiResponse` 的裸 Axum JSON
- 已有稳定 token 时仍把 `msg` 写成自由发挥的英文句子
- 在 `From<MeloError>` 中堆脆弱的精确字符串匹配却不写测试（应补 `tests/api_server.rs` 用例）

---

## 真实锚点

- `src/core/error.rs`
- `src/api/error.rs`
- `src/api/response.rs`
- `src/cli/client.rs`
- `tests/api_server.rs`
