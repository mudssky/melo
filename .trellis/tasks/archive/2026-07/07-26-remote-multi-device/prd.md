# 远端多设备访问基座

## 状态
**planning** — 父任务只做地图与契约，不写业务代码。

更新：2026-07-26

## 背景
Web 基本验收后，daemon 可作家庭/远端音乐中枢。浏览器出声已支持多设备「各自听」雏形，但缺鉴权、部署硬化、每端会话隔离与服务器出声互斥。

一页备忘：`docs/roadmap-remote-multi-device.md`  
关联迭代树：`07-26-iteration-roadmap`（听感/库，不重复）。

## 产品主路径
- **默认**：共享曲库 + **各端浏览器播放**（不抢服务器喇叭）
- **高级**：服务器出声，**同时仅一个 controller**
- 存储：**继续 SQLite + 单 daemon 写**

## 子任务地图

### MVP-Remote（P0）
| 任务 | 职责 |
|---|---|
| `07-26-daemon-auth` | API/WS 鉴权 |
| `07-26-web-auth-client` | Web 凭证 |
| `07-26-remote-deploy-hardening` | bind/CORS/TLS 文档与开关 |

### MVP-Remote+（P1–P2）
| 任务 | 职责 |
|---|---|
| `07-26-multi-client-playback-session` | per-client 队列（local） |
| `07-26-server-output-mutex` | 扬声器控制权 |
| `07-26-device-presence` | 连接可见性 |

### 体验（P2）
| 任务 | 职责 |
|---|---|
| `07-26-mobile-web-layout` | 移动布局 |
| `07-26-service-discovery-mdns` | 发现 |
| `07-26-stream-resilience-bandwidth` | 弱网/带宽 |

### 远景（P3）
| 任务 | 职责 |
|---|---|
| `07-26-guest-permission-tiers` | 访客/主人 |
| `07-26-share-link-readonly` | 只读分享链 |

## 父职责
- 跨任务契约（见 design）
- 分期与依赖
- 不实现代码

## 规划层验收
- [x] 子任务齐全且 prd/design/implement 可开工
- [x] 备忘落地
- [x] 与 iteration 树边界写清
