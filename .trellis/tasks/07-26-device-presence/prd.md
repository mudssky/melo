# 已连接设备/会话可见性

## 状态
**planning · MVP-Remote+ · P2**

## 目标
管理端可见活跃 client（id 短码、名称、模式、是否 output lock）。

## In scope
- 注册/心跳/过期
- `GET /api/system/clients`（需 auth）
- Web 设置或状态页列表
- 可选：踢下线

## Out of scope
- 地理位置

## 验收
- [ ] 两客户端连接可见两条
- [ ] 过期消失
