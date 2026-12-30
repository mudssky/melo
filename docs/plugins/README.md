# Melo v2 插件开发与安装指南

Melo v2 内置基于 `rquickjs` 的轻量无头 JS 沙盒插件引擎。插件仅需两个文件即可运行，无需 Node.js、npm 或浏览器依赖，可通过单目录拷贝或 Web UI 上传 `.zip` 热加载。

## 1. 插件包目录结构

```text
<plugin-id>/
├── manifest.json   # 清单、能力声明、域名白名单、可选动态配置表单
└── index.js        # 通过 module.exports 或 globalThis.meloPlugin 导出扩展点方法
```

完整 TypeScript 类型契约请参考 [melo-plugin.d.ts](melo-plugin.d.ts)，离线示例插件见 [examples/plugins/mock-scraper](../../examples/plugins/mock-scraper/)。

## 2. 宿主机内置能力（`globalThis.melo`）

- `melo.http.fetch(input, init?)`：受控 HTTP 桥接，强制校验 `permissions.domains` 白名单、禁用 3xx 重定向绕过、防 SSRF、60 req/min 限流，并在 `resp.set_cookies` 中保留全部多条 `Set-Cookie`。
- `melo.config.get(key) / all()`：读取用户在 Web UI 按 `config_schema` 填写的配置；`secret` 字段 API 脱敏且自动从日志打码。
- `melo.cache.get/set/delete`：按插件隔离的 SQLite 持久化 KV 缓存（支持 TTL，单值 64 KiB，单插件最多 256 键）。
- `melo.crypto.*`：纯 Rust `md5` / `sha1` / `sha256` / `hmacSha256` / `aesEncrypt` / `aesDecrypt` / `des3Decrypt` / `randomHex` / `uuid`。
- `melo.codec.*`：纯 Rust `base64Encode` / `base64Decode` / `zlibInflate` / `gzipDecompress`（强制 8 MiB 输出防炸弹上限）。
- `melo.log(level, msg)`：宿主机结构化日志。

## 3. 两阶段聚合刮削契约

1. `scrapeMetadata(req)` 返回带有 `external_id`、高清 `cover_url` 与完整元数据的候选列表。
2. 用户在「编辑歌曲信息 → 在线刮削」点选候选后，宿主机自动以 `external_id` 调用同源 `searchLyrics(req)` 拉取精准逐字歌词（支持 `yrc` / `qrc` / `krc` / `lrc` 与译文），并经域名白名单代理拉取封面预览与分辨率。

## 4. 安装与热重载

- 在 Web UI「插件」页点击 **安装插件 (.zip)** 上传压缩包（根目录或单层子目录包含 `manifest.json` 即可），宿主机预校验通过后自动热重载。
- 手工修改本地插件目录中的 `index.js` 后，点击 **热重载** 或调用 `POST /api/plugins/reload` 即可免重启生效。
- 面向 AI 辅助开发新插件时，可直接复用仓库内置 Skill：`.agents/skills/melo-plugin-dev/SKILL.md`。
- 若宿主机运行 Clash / Mihomo / Sing-box TUN（Fake-IP 段 `198.18.0.0/15`）或需走显式出站代理访问海外源（如 iTunes / LRCLIB），可在 `config.toml` 的 `[plugins]` 段显式开启 `allow_fake_ip_proxy = true` 或配置 `proxy_url = "http://127.0.0.1:7890"`（默认关闭以保持严格 SSRF 防护）。
