# 局域网服务发现（mDNS/文档主机名）

## 状态
**planning · 体验 · P2**

## 目标
降低「记 IP」成本：mDNS 广播或文档化稳定主机名；Web 可选发现。

## In scope
- 评估：daemon 内 mDNS vs 仅文档（`.local`）
- 若实现：服务名 `melo._http._tcp` 或等价
- 文档：路由器主机名方案
- 安全：发现不等于无鉴权

## Out of scope
- 广域发现
- 蓝牙

## 验收
- [ ] 文档可跟做或 mDNS 可被浏览发现
- [ ] 与 auth 同时存在时仍需 token
