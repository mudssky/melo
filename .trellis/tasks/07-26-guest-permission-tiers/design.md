# 设计：权限分级

## 1. 方案决策

| 决策 | 选择 |
|---|---|
| 角色 | 一期仅 `listener` \| `admin` |
| 配置兼容 | 仅 `auth.token` → 视为 admin；新增 listener 映射 |
| 执行点 | 鉴权中间件解析 role → `request.extensions`；**写敏感路由**再 `require_admin` |
| 失败 | 403 + `1403` + `forbidden`（已认证但无权限）；未认证仍 401 |
| Web | `GET /api/system/me` 或 bootstrap 含 `role`；藏按钮非唯一安全边界（服务端强制） |

## 2. 授权表（契约）

| 路由类 | listener | admin |
|---|---|---|
| health | ✓（匿名） | ✓ |
| 库读、stream、playlist 读 | ✓ | ✓ |
| queue/player **client 域** | ✓ | ✓ |
| queue/player **server 出声** | 可配置：默认 ✓ 听控或 ✗ 仅 admin——**推荐 listener 可控出声若持 mutex**（家庭访客遥控） | ✓ |
| library scan / 写 | ✗ | ✓ |
| organize / 破坏性 | ✗ | ✓ |
| system config 写、auth 相关 | ✗ | ✓ |
| clients kick、share 创建 | ✗ | ✓ |
| OpenAPI network 模式 | ✗ 或只读 | ✓ |

**实现必须**把表落成代码常量或宏，避免散落 if。

## 3. 配置示例

```toml
[auth]
enabled = true

[[auth.principals]]
token_env = "MELO_API_TOKEN"   # 或明文 token 仅 example
role = "admin"

[[auth.principals]]
token_env = "MELO_LISTENER_TOKEN"
role = "listener"
```

一期也可简化为双字段以免大改配置结构——implement 选 **最小可测** 结构并保持 example 注释。

## 4. 数据

- 无用户表；角色绑 token  
- 不记审计日志一期（share 任务另做）

## 5. 风险

| 风险 | 缓解 |
|---|---|
| 只藏 UI 未护 API | 强制服务端表 |
| 破坏单 token 用户 | 默认 admin 兼容 |
| stream 成泄压 | listener 允许 stream 是特性；分享链再缩 scope |

## 6. 边界

In：双角色、中间件、表、Web 藏入口、测。  
Out：细粒度 RBAC、OAuth、多租户。
