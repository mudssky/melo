# 设计：Web 鉴权客户端

> 依赖 daemon-auth：Bearer、`code=1401`、health 匿名、WS 通道优先级。

## 1. 方案决策

| 决策 | 选择 |
|---|---|
| 存储 | `localStorage['melo.apiToken']`；baseUrl 仍 `melo.baseUrl` |
| 注入点 | **唯一** `apps/web/src/api/client.ts` 的 request 封装；禁止页面手写 Authorization |
| 探活 | `probeHealth(baseUrl)` **不**强制 token（health 匿名）；「测试连接」可额外用带 token 的轻量 API 做第二步（可选） |
| 401 UX | 全局：toast/横幅 + Settings 锚点；播放器不静默失败 |
| 脱敏 | 错误信息、Sentry 类、`console` 禁止打印 token；UI 用 password 型输入 |
| WS | 与 daemon 终稿一致：优先把 token 放进连接 URL query（浏览器限制）；CLI 头方案不阻塞 Web |

## 2. 数据 / API（客户端）

```ts
// 键名契约（勿改）
export const API_TOKEN_STORAGE_KEY = 'melo.apiToken'

getStoredApiToken(): string | null
setStoredApiToken(token: string): void
clearStoredApiToken(): void

// apiGet/Post/Delete 内部：
headers.Authorization = `Bearer ${token}`  // 仅当 token 非空
```

- `ApiClientError`：识别 HTTP 401 或 envelope `code===1401`，设 `error.code = 'unauthorized'`
- React Query：401 时可 `setQueryData` 不缓存敏感；invalidate 在保存 token 后

## 3. UI

- `ConnectionForm`：Base URL + API Token 两字段；保存同时写两键；「清除凭证」
- 非 loopback baseUrl 且无 token：设置页警告条（软提示，因鉴权是否开启只有 daemon 知）
- `ConnectionBadge`：可选显示「已认证 / 未配置 token」（不显示 token 内容）

## 4. WS（`apps/web/src/api/ws.ts`）

- 建连：`wsUrl = httpToWs(base) + path + (token ? ?token=encodeURIComponent(token) : '')`
- 若 daemon 改首帧 auth：连接后立即 send auth 帧；超时关连并抛 unauthorized
- 重连复用同一存储 token（与 playback-hardening 重连策略兼容，不另造轮子）

## 5. 边界

| In | Out |
|---|---|
| 存储、注入、401 UX、WS、i18n、测试 | daemon 中间件、CORS、角色、分享链 |

## 6. 风险

| 风险 | 缓解 |
|---|---|
| XSS 读 localStorage | 与今日 baseUrl 同级；远期 HttpOnly 需 BFF，非本期 |
| token 进 React Query devtools | 不把 token 放 queryKey |
| 与 Vite 代理双环境 | dev 仍走代理；token 对 daemon 生效与否取决于目标是否开 auth |
| playNow stream 直链 `<audio src>` | **关键**：HTMLAudio 无法自定义 Authorization 头 → stream URL 必须带 `?token=` 或 cookie 方案；**本任务与 daemon 共同约定 stream 允 query token**（写进双方 design，实现时改 stream 鉴权提取） |

### Stream 特例（强制）

浏览器 `<audio>` / `fetch` 带 Range 的 local 播放：

1. **优选**：stream 请求走已注入的 `fetch` + blob/MSE（若已有则复用）  
2. **若必须用 src URL**：URL 查询参数 `token=`，daemon stream 中间件与 HTTP Bearer **同等接受**（daemon-auth implement 已列 stream 受保护；提取逻辑须含 query）

## 7. 与出声语义

- 不改变 local/remote/skip/select  
- 仅保证「能连上受保护 daemon」
