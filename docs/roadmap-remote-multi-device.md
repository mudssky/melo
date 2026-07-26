# Melo 远端多设备备忘

> 日期：2026-07-26  
> 任务树：`.trellis/tasks/07-26-remote-multi-device/`  
> 关联：`docs/roadmap-post-web-basic.md`、`07-26-iteration-roadmap`（听感/库真相，不重复立项）

## 产品判断

- **SQLite + 单 daemon 写** 仍正确；多设备经 HTTP/WS，不直连库、不必上 PG。
- **Web 已覆盖约 60%**：base URL、浏览器 stream 出声、库/歌单/队列 UI。
- 缺口在 **安全边界 + 多会话语义 + 部署约定**，不是再做一个前端。

## 三种玩法（须先选主路径）

| 模式 | 含义 | 现状 | 目标 |
|---|---|---|---|
| **A 各端自己播** | 共享曲库，浏览器解码 | 默认 local | **主路径** |
| **B 客厅一根遥控** | 服务器扬声器全局一份 | remote 出声 | 高级；要互斥 |
| **C 混合** | A 默认，偶发切 B | 设置页出声方式 | 保持 |

## 分期

| 切片 | 成功标准 | 任务 |
|---|---|---|
| **MVP-Remote** | 多设备可安全打开 Web 试听 | `daemon-auth` · `web-auth-client` · `remote-deploy-hardening` |
| **MVP-Remote+** | 多端日常听不互踩；扬声器不抢 | `multi-client-playback-session` · `server-output-mutex` · `device-presence` |
| **体验** | 手机好用、好发现、弱网不崩 | `mobile-web-layout` · `service-discovery-mdns` · `stream-resilience-bandwidth` |
| **远景** | 访客/分享 | `guest-permission-tiers` · `share-link-readonly` |

## 与 iteration 树分工（不重复）

| 需求 | 归属 |
|---|---|
| 播放状态机/重连 | `07-26-web-playback-hardening` |
| 打开恢复现场 | `07-26-web-session-bootstrap`（先全局；per-client 在本树） |
| 库变更刷新 | `07-26-ws-client-library-refresh` |
| 契约 CI / 冒烟 | Wave0（冒烟应加鉴权用例） |
| 鉴权 / 多会话 / 部署 | **本树** |

## 明确不做

- 为多设备换 PostgreSQL  
- 多 daemon 共享同一 SQLite 文件  
- 云账号/联邦（远景外）  
- 无鉴权默认 `0.0.0.0` 暴露

## 推荐顺序

```
daemon-auth ──► web-auth-client
     └──► remote-deploy-hardening（可与 web-auth 并行后半）
multi-client-playback-session（依赖 auth 识别 client）
server-output-mutex ∥ device-presence
mobile / mdns / stream（体验，可并行）
guest / share-link（最后）
```

## 部署文档

- 局域网 / 反代 TLS 操作清单：[`docs/deploy-remote.md`](./deploy-remote.md)  
  （bind、CORS allowlist、Caddy、与 `auth_required_for_non_loopback` 排障）
- 主机名 / 服务发现（一期文档优先，mDNS 可选）：[`docs/service-discovery.md`](./service-discovery.md)  

- 每客户端 local 队列隔离：daemon 支持 `X-Melo-Client-Id` / `X-Melo-Playback-Target`（`multi-client-playback-session`）
- 服务器出声互斥：`/api/player/output/*` 租约锁（`server-output-mutex`）；local 域不检查

细节与契约见父任务 `prd.md` / `design.md` / `implement.md`。
