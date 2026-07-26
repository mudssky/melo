# 已连接设备/会话可见性

## 状态
**planning · MVP-Remote+ · P2**  
**依赖建议**：auth；client_id（multi-client）；可选 mutex holder 字段复用

## 目标
管理端（主人 Web/设置页）可见当前活跃客户端：短 id、自报名称、播放模式、是否持有 output lock、最后心跳。

## In scope
- 注册：WS 连接 hello 或 `POST /api/system/clients/hello`
- 心跳：WS ping 或显式 heartbeat；TTL 默认 60s
- `GET /api/system/clients`（需 auth）返回列表
- Web 设置或「设备」小节只读列表
- 可选：`POST /api/system/clients/{id}/kick`（断其 WS / 标失效）——一期可只做列表

## Out of scope
- 地理/IP 精准定位展示（可存 IP 但不做地图）
- 推送通知到手机 OS

## 验收
- [ ] 两客户端在线 → 列表两条  
- [ ] 停止心跳超过 TTL → 消失  
- [ ] 响应无 token 明文；client_id 可截断显示  
- [ ] 未鉴权 → 401  

## 隐私
仅短 id + 用户自报名称；日志不dump全量头。
