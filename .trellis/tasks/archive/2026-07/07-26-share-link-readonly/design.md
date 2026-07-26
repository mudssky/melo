# 设计：只读分享链接

## 1. 方案决策

| 决策 | 选择 |
|---|---|
| 存储 | SQLite 表 `share_links`（单 daemon 写，符合三树） |
| token | 创建时生成随机；**只存 SHA-256 hash** |
| 鉴权复用 | 中间件识别 share principal → capabilities ⊆ listener + scope  
| 入口 | SPA 路由 `/share/:publicId` + localStorage 临时 token；或 query 一次性 |
| 过期 | `expires_at` UTC；比较服务端时间 |
| 撤销 | `revoked_at` 非空即失效 |

## 2. 数据模型

```sql
CREATE TABLE share_links (
  id TEXT PRIMARY KEY,           -- public id (ulid/uuid)
  token_hash BLOB NOT NULL,      -- sha256
  scope_kind TEXT NOT NULL,      -- library | playlist
  scope_ref TEXT,                -- playlist name if any
  expires_at TEXT NOT NULL,      -- RFC3339
  revoked_at TEXT,
  created_at TEXT NOT NULL,
  label TEXT,
  use_count INTEGER NOT NULL DEFAULT 0
);
```

## 3. API

| Method | Path | 角色 |
|---|---|---|
| POST | `/api/shares` | admin：`{scope, ttl_hours, label?}` → `{id, token, url, expires_at}` **token 仅此一次** |
| GET | `/api/shares` | admin 列表（无明文 token） |
| DELETE | `/api/shares/{id}` | admin 撤销 |
| （隐式） | 任意 API | share Bearer 走 authz + scope 过滤 |

Scope 过滤：playlist 范围时 songs/stream 必须属于该 playlist；越权 403。

## 4. Web

- 设置页「分享」：创建、复制链接、撤销列表  
- `/share/:id`：精简壳（库或歌单 + player local）；无设置/扫描  
- 打开链：提示粘贴 token 或 URL fragment 带 token（`#token=` 避免进 access log——**推荐 fragment**）

## 5. 风险

| 风险 | 缓解 |
|---|---|
| token 进 Referer | fragment + 同站 |
| 范围过宽 | 默认 playlist 而非全库；UI 强调 |
| 与 listener 双轨 | share 是临时 principal，不替代长期 listener token |
| 表迁移 | 标准 migrator |

## 6. 边界

In：表、CRUD、中间件 scope、只读 UI、过期撤销。  
Out：付费、评论、上传、多租户计费。

## 7. 与父非目标

仍单 SQLite 写者；不做端到端加密同步。
