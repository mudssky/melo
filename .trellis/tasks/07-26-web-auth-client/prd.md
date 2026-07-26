# Web 客户端鉴权与凭证存储

## 状态
**planning · MVP-Remote · P0**  
**依赖**：`07-26-daemon-auth`（HTTP/WS 约定、401 code、health 豁免）

## 目标
Web 可配置并持久化 API token；所有 HTTP/WS 自动带凭证；401 时明确引导设置；完整 token 永不进 UI 日志与错误条。

## 背景
当前 `ConnectionForm` 仅存 `melo.baseUrl`；`api/client.ts` 无 Authorization。远端 daemon 开启 auth 后，Web 将全面 401，必须本任务收口。

## In scope
- localStorage 键：`melo.apiToken`（与 `melo.baseUrl` 并列，名称固定）
- 设置页连接区：token 输入、保存、清除、可选「显示/隐藏」
- `apiGet`/`apiPost`/`apiDelete` 与 stream 相关 fetch **统一**注入头
- WS 连接按 daemon 方案带 token（query 或首帧，与 daemon-auth 终稿一致）
- 401 / code=1401 → 非技术黑盒：提示「需要 API Token」并链到设置
- 单测：mock 401、带头请求、存储 round-trip；不 snapshot 真实 token 值到测试名

## Out of scope
- 刷新令牌旋转、SSO、生物识别保险箱
- 多 token 角色切换 UI（→ guest-permission-tiers）
- 修改 daemon 鉴权算法

## 验收
- [ ] 配置正确 token 后可访问受保护 API 与 WS
- [ ] 错误/空 token 显示明确错误，且 DOM/console 无完整 token
- [ ] 清除 token 后行为与未配置一致
- [ ] health 探活可不带 token（与 daemon 一致）
- [ ] i18n 中英文案齐全（至少 zh 主路径）

## 依赖与顺序
1. daemon-auth 合并或接口冻结  
2. 本任务  
3. 冒烟脚本后续加「带 token」用例（iteration acceptance-smoke，非本任务必做）
