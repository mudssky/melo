# 只读分享链接（过期）

## 状态
**planning · 远景 · P3**  
**依赖**：`daemon-auth`；建议 `guest-permission-tiers`（listener 能力复用）

## 目标
主人生成**有时限**的只读分享凭证：好友可听/看约定范围（全库只读或单歌单），**不能**管理、扫描、改配置；可撤销；过期 401。

## In scope
- 数据表：share 记录（id、token hash、scope、exp、revoked、created_at、use_count 可选）  
- API：创建 / 列表 / 撤销（admin）  
- 中间件：Bearer **或** path 专用 share token 映射为 `Role::Listener` + scope 过滤器  
- 范围：`scope=library_read` \| `playlist:<name>`  
- 过期与撤销校验  
- 受限 Web 入口：`/share/:id` 只读播放器子集（或同一 SPA 读 query token）  
- 最小审计：创建/撤销日志（tracing info，无 PII 外的 token 明文）

## Out of scope
- 社交平台一键发帖、付费、转码、上传  
- 可写协作歌单  

## 验收
- [ ] 过期后 401/403  
- [ ] 有效 share 调 scan → 403  
- [ ] 有效 share 可 stream 允许范围内曲  
- [ ] 撤销后立即失效  
- [ ] DB 仅存 hash，不存明文 token（创建响应返回一次明文）

## 安全
高熵 token（≥128 bit）；TLS 文档要求；rate limit 可选非必须。
