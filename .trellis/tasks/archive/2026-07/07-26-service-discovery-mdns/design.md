# 设计：服务发现

## 1. 方案决策（冻结）

| 阶段 | 方案 | 验收角色 |
|---|---|---|
| **一期（本任务默认交付）** | 纯文档：固定主机名、DHCP 预约、`http://<hostname>:38123`、与 Caddy 域名 | **可过任务验收** |
| **二期（可选同任务 flag）** | daemon 侧 mDNS 广告 | 平台权限允许时 |

**不选**强制依赖 Avahi/Bonjour 才能合并——macOS/Windows/Linux 差异与沙箱权限会拖死 P2。

## 2. 文档方案内容要点

1. 路由器为 macmini/NAS 设 DHCP 名如 `melo-host`  
2. 手机访问 `http://melo-host:38123` 或反代 `https://music.lan`  
3. 仍配置 Web baseUrl + token（链 web-auth、deploy-remote）  
4. 故障：mDNS `.local` 在部分 Android 需关私人 DNS  

## 3. 若实现 mDNS（可选）

```toml
[daemon.discovery]
mdns = false
service_name = "melo"
```

- 库：评估 `mdns-sd` / `astro-dnssd` 等，**feature = "mdns"`** 编译期或运行 flag  
- 广告：地址=实际 bind 可达单播 IP（`0.0.0.0` 时选主接口 IP，注意多网卡）  
- TXT: `ver`, `api=/api`；**无 token**  
- 与 auth：连接后仍 401 直至 token  

## 4. Web

- 不强制 WebRTC/扫描；设置页 Markdown/链接「找不到服务器？」→ docs  

## 5. 边界与风险

| 风险 | 缓解 |
|---|---|
| 多网卡错误 IP | 文档人工填 baseUrl 仍是 Source of Truth |
| 泄露存在性 | 局域网威胁模型可接受；公网禁止 mdns |
| 依赖增重 | flag 默认 off |

## 6. 非目标

不做云中继发现；不做自动填 token。
