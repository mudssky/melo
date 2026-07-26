# Notes · service-discovery-mdns

## 交付（一期 = 文档优先）
- `docs/service-discovery.md`：主机名/固定 IP 优先；auth 必填；`.local` 平台注意；二期 mDNS 约定
- 链接：`docs/deploy-remote.md`、`docs/roadmap-remote-multi-device.md`
- `config.example.toml`：`[daemon.discovery]` 注释（默认 mdns=false；无运行时解析，零行为变化）
- Web：`ConnectionForm` 「找不到服务器？」折叠帮助 + i18n

## 未做（follow-up）
- 实际 mDNS 库集成 / Cargo feature（design 明确可裁剪）
- 浏览器端扫描 API

## 验证
```bash
test -f docs/service-discovery.md
rg -n "token|主机名|mdns|auth" docs/service-discovery.md
rg -n "discoveryHelp|service-discovery" apps/web docs config.example.toml
```
