# 设计：多客户端会话

## 模型
`ClientPlaybackSession { client_id, queue, index, repeat, shuffle, updated_at }`

## API 形态（二选一，实现定）
**A.** 头 `X-Melo-Client-Id` 使现有 `/api/queue/*` 与 skip 映射到 client 域（local 约定）  
**B.** 新前缀 `/api/client/queue/*`  

推荐 **A + 显式 mode**：仅当客户端声明 local 意图或头存在时入 client 域；服务器出声 API 仍全局。

## 持久化
一期内存 + 定时淘汰；可选落库防刷新丢失（与 web-session-bootstrap 对齐可二期）。

## 冲突
Client 会话不写 mpv；只 select 元数据供 stream。
