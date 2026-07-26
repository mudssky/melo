# 访客只读与主人权限分级

## 状态
**planning · 远景 · P3**  
**硬依赖**：`07-26-daemon-auth`

## 目标
至少两档：**listener**（听/看库/播）vs **admin**（扫库/整理/改配置/分享管理）。用多 token 或 token→role 映射，无需完整 RBAC 产品。

## In scope
- 配置：`auth.tokens` 列表 `{ token, role }` 或 `auth.token`=admin + `auth.listener_token`  
- 路由授权表（见 design）  
- 中间件：鉴权后插入 `Role` 扩展；handler 或 layer 拒权 → **403** `code=1403` `forbidden`  
- Web：按角色藏「扫描/设置写/整理」入口  
- 测试矩阵：listener 调 scan → 403；admin → 200  

## Out of scope
- LDAP/OIDC、完整 UI 用户管理、每歌单 ACL  
- 分享链（→ share-link-readonly，可复用 role=listener 子集）

## 验收
- [ ] listener 无法 scan/organize/改敏感 config  
- [ ] listener 可 list 歌曲 + stream + 有限播放  
- [ ] admin 全功能  
- [ ] 单 token 旧配置 = admin 兼容  

## 顺序
auth →（本任务）→ share-link 可依赖 listener 语义。
