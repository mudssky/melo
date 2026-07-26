# 设计：远端部署硬化

## Bind
默认 `127.0.0.1`；局域网需显式 `0.0.0.0` + auth。

## CORS
显式 allowlist；禁止反射任意 Origin。

## TLS
Daemon 不强制终结 TLS；文档给 Caddy `reverse_proxy` 示例。

## 与 Vite dev
dev 代理与生产 CORS 分开文档，避免混用。
