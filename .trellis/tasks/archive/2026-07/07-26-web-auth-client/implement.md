# 实施：Web 鉴权客户端

## 依赖

| 依赖 | 说明 |
|---|---|
| **硬** `07-26-daemon-auth` | 401 code、Bearer、health、**stream 接受 query token** |
| 软 | 现有 `ConnectionForm`、`client.ts`、`ws.ts`、`localAudio` |

## 步骤

1. [x] 存储 API：`API_TOKEN_STORAGE_KEY` / get/set/clear
2. [x] 请求注入 + 401/`code=1401` → unauthorized
3. [x] Stream / localAudio：`songStreamUrl` + `withApiTokenQuery`
4. [x] WS：`resolveWsUrl` 附加 `?token=`
5. [x] 设置 UI：token 字段、显示/隐藏、清除
6. [x] 401 引导：`AuthBanner` + topbar 配置状态
7. [x] i18n zh/en
8. [x] 测试：client.auth + ConnectionForm token

## 额外

- 最小 daemon 补丁：HTTP middleware 接受 query `token`（与 stream/HTMLAudio 契约对齐；非 rewrite）

## 验证

```bash
pnpm --filter @melo/web test   # 91/91
pnpm --filter @melo/web typecheck
cargo test --lib extract_query_token
cargo test --lib is_authorized_with_query
```

## 完成定义

- [x] 正确 token 下 HTTP + WS + stream 主路径可用（注入/query）
- [x] 错误 token 有明确 UX，无 token 泄漏
- [x] 键名 `melo.apiToken` 固定
- [x] 与 daemon-auth 通道一致
- [x] 单测覆盖注入与 401
- [x] task notes 已更新

## Implementation notes (2026-07-26)

### 前端
- `client.ts`：token 存储、`buildAuthHeaders`、`apiRequestJson`、unauthorized 订阅
- `ws.ts` / `songStreamUrl`：query token
- `ConnectionForm` + `AuthBanner` + i18n
- 测试 91 通过

### 后端（最小）
- `is_authorized_with_query` + `extract_query_token`；middleware 读取 URI query
