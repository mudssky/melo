# 局域网服务发现（mDNS / 文档主机名）

## 状态
**planning · 体验 · P2**

## 目标
降低「记 IP」成本：一期以**文档化稳定主机名**过验收；二期可选 daemon 内 mDNS 广播。发现 **≠** 免鉴权——仍须 token。

## In scope
- 评估结论写入 design（本文件已收敛）：**一期文档方案必做**；mDNS 为 **feature flag 可选**
- 文档：路由器 DHCP 主机名 / `melo.local` 注意事项（mDNS 多 OS 差异）
- 若实现 mDNS：服务类型建议 `_melo._tcp` 或 `_http._tcp` + TXT `path=/` `ver=`
- TXT **禁止**含 token
- Web：设置页「如何找到服务器」帮助链到文档（不强制实现浏览器端发现 API）

## Out of scope
- 广域/公网发现、蓝牙、NFC
- 替代 auth

## 验收
- [ ] `docs/` 中有可跟做的主机名或 mDNS 说明，并强调 auth  
- [ ] 若启用 mDNS flag：可用发现工具看到服务且无 secret  
- [ ] 不启用 flag 时 daemon 行为不变  

## 依赖
`remote-deploy-hardening` 文档可互相链接；auth 已存在更佳。
