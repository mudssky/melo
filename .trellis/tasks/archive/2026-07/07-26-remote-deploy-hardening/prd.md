# 远端部署绑定/CORS/TLS 文档与开关

## 状态
**planning · MVP-Remote · P0**  
**协同**：`daemon-auth`（非 loopback 必须 auth）；不替代鉴权本身。

## 目标
生产可安全把 melo daemon 暴露到局域网/反代后：`daemon.host` 绑定、CORS allowlist、TLS 由反代终结的文档与配置开关齐全；默认仍安全（loopback）。

## 背景
- 今日：`DaemonSettings.host` 默认 `127.0.0.1`，`server.rs` 内 `build_cors_layer` 对本地 Vite/Tauri origin 较宽。  
- 远端场景需要：**显式**绑 `0.0.0.0`、**显式** CORS、**文档化** Caddy，且与 auth 硬规则交叉说明。

## In scope
- 配置：`daemon.host` / `base_port` 文档化；新增或收敛 `daemon.cors_origins: Vec<String>`（空=保持开发默认策略或仅 loopback Web，**实现选一并写 design**）
- 启动日志：打印 bind、auth.enabled、cors 模式（不打印 token）
- 文档一页：`docs/deploy-remote.md`（局域网最小清单 + 公网反代）
- 与 auth：非 loopback 必须 auth 的交叉链接
- example 配置注释

## Out of scope
- 内置 ACME / Let’s Encrypt 在 daemon 内
- Cloudflare Tunnel 产品化（文档「可选用」一句即可）
- 改 SQLite 路径策略

## 验收
- [x] example + docs 可跟做：局域网两设备打开 Web
- [x] 错误 Origin 在生产 cors 模式下被拒（浏览器预检失败可观察）
- [x] 默认 host 仍 loopback；文档禁止「无 auth 的 0.0.0.0」
- [x] 与 daemon-auth 启动失败场景在文档有排障表
