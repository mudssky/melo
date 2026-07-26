# 设计：权限分级

## 角色
`listener` | `admin`

## 表
| 路由类 | listener | admin |
|---|---|---|
| 库读/stream/播放 | ✓ | ✓ |
| scan/organize/config 写 | ✗ | ✓ |
