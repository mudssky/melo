# 访客只读与主人权限分级

## 状态
**planning · 远景 · P3**  
**依赖**：daemon-auth

## 目标
至少两档 token/角色：listen-only vs admin（扫库/整理/配置）。

## In scope
- 角色模型与路由授权表
- 配置多 token 或 token→role 映射
- Web 按角色藏按钮
- 测试矩阵

## Out of scope
- 完整 RBAC UI
- LDAP

## 验收
- [ ] listen token 无法 scan
- [ ] admin 全功能
