# 实施：Web 鉴权客户端

## 依赖

| 依赖 | 说明 |
|---|---|
| **硬** `07-26-daemon-auth` | 401 code、Bearer、health、**stream 接受 query token** |
| 软 | 现有 `ConnectionForm`、`client.ts`、`ws.ts`、`localAudio` |
| 不阻塞 | mobile-web-layout、mutex |

## 步骤

1. **存储 API**（`apps/web/src/api/client.ts`）  
   - 增加 `API_TOKEN_STORAGE_KEY`、`get/set/clearStoredApiToken`  
   - 单测 round-trip（jsdom localStorage）

2. **请求注入**  
   - 所有 `apiGet`/`apiPost`/`apiDelete` 合并 headers：已有 init.headers 可覆盖，默认附加 Bearer  
   - 解析 401 / `code===1401` → `ApiClientError` 标记  
   - **禁止**把 token 写入 error.message

3. **Stream / localAudio**  
   - 审计 `localAudio.ts` / `useLocalAudio.ts` / `playNow.ts`：若用裸 URL，拼 `token` query（仅当有 token）  
   - 与 daemon 提取逻辑联调清单写入 PR 描述

4. **WS**  
   - 改 `apps/web/src/api/ws.ts`：连接带 token；重连保持  
   - 鉴权失败事件上报 UI

5. **设置 UI**  
   - `ConnectionForm.tsx`：token 字段、保存/清除、password 输入  
   - 保存后 `invalidateQueries`（health、config、library 等现有 key）  
   - `SettingsPage` 样式复用 module.css

6. **401 引导**  
   - 轻量：`ConnectionBadge` 或 AppShell 横幅「未授权，前往设置」  
   - 点击路由到 settings；不自动清空用户输入中的 token

7. **i18n**  
   - `apps/web/src/i18n` 相关字典：token 标签、hint、unauthorized、cleared

8. **测试**  
   - `ConnectionForm` / client 单测  
   - mock fetch 断言 Authorization 头存在且值正确  
   - 断言错误 DOM 不含 token 字符串

## 文件列表

| 路径 | 动作 |
|---|---|
| `apps/web/src/api/client.ts` | 存储 + 注入 + 401 |
| `apps/web/src/api/ws.ts` | 连接凭证 |
| `apps/web/src/api/system.ts` | probe 是否带 token 的注释/可选第二探 |
| `apps/web/src/features/settings/ConnectionForm.tsx` | UI |
| `apps/web/src/features/settings/SettingsPage.module.css` | 样式 |
| `apps/web/src/features/player/localAudio.ts` 等 | stream URL |
| `apps/web/src/components/ConnectionBadge.tsx` | 状态 |
| `apps/web/src/i18n/**` | 文案 |
| `apps/web/src/**/*.test.ts(x)` | 新/改测 |
| `apps/web/src/api/client` 相关 test | |

## 验证

```bash
# 前端单测（实现阶段）
pnpm --filter web test -- ConnectionForm
pnpm --filter web test -- client

# 手工（daemon auth 已开）
# 1. 不填 token → 库列表 401 提示
# 2. 填正确 token 保存 → 库/播放可用
# 3. DevTools Application 可见 melo.apiToken；Console 无完整 token 打印
# 4. local 模式切歌 stream 200
```

## 完成定义

- [ ] 正确 token 下 HTTP + WS + stream 主路径可用  
- [ ] 错误 token 有明确 UX，无 token 泄漏  
- [ ] 键名 `melo.apiToken` 固定并文档化  
- [ ] 与 daemon-auth 通道一致（无第二套私协议）  
- [ ] 单测覆盖注入与 401  
- [ ] task.json relatedFiles 已更新  

## 非目标复查

不实现 OAuth、不改出声语义、不在此任务改 CORS。
