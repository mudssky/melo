# 在线歌词：官方 lrclib provider

Melo 内置 **lrclib**（[lrclib.net](https://lrclib.net)）作为官方在线歌词源。  
**默认关闭外网**；本地嵌入/sidecar 歌词始终优先。

## 开关（双门闩）

| 键 | 默认 | 含义 |
|----|------|------|
| `library.lyrics.online_enabled` | `false` | 总开关；false 时不构造任何在线 provider |
| `library.lyrics.providers.lrclib.enabled` | `false` | 单独启用 lrclib |
| `library.lyrics.providers.lrclib.base_url` | `https://lrclib.net` | API 根；仅 http/https |
| `library.lyrics.providers.lrclib.timeout_ms` | `5000` | 超时毫秒 |
| `library.lyrics.log_provider_calls` | `false` | 请求/失败 tracing（可能含曲名） |

示例（`config.example.toml` 同步）：

```toml
[library.lyrics]
online_enabled = true
log_provider_calls = true

[library.lyrics.providers.lrclib]
enabled = true
base_url = "https://lrclib.net"
timeout_ms = 5000
```

两开关都为 `true` 后，对**本地无词**的曲目，`GET /api/library/songs/{id}/lyrics`（及内部 `song_lyrics`）会尝试在线抓取并写回库。

## 合并顺序（离线优先）

1. 库内已有非空 `lyrics` → **不**请求在线  
2. 否则若双门闩开启 → `fetch_from_enabled_providers`  
3. provider 失败/超时/未命中 → API 仍返回空词或仅本地字段，**不**把堆栈回给客户端  

## 安全

- **默认不联网**；开启即向配置的 `base_url` 发送曲名/艺人/时长（隐私自负）。
- `base_url` 校验：禁止 `file:`、URL 凭据、非 loopback 的私网/链路本地字面量 IP。
- HTTP 客户端 **不跟随重定向**，且请求 host 必须与 base 同源（防 SSRF / open redirect）。
- 请勿把 `base_url` 指到不可信主机。

## 失败时看什么

开启 `log_provider_calls = true` 后，日志可能出现：

| 消息片段 | 含义 |
|----------|------|
| `lrclib_timeout` | 超时 |
| `lrclib_connect:…` | 连接失败 |
| `lrclib_http_5xx` | 上游非 2xx |
| `lrclib_ssrf_*` / `lrclib_base_url_*` | 配置或 SSRF 守卫拒绝 |
| `online lyrics provider failed` | 该 provider 失败，继续尝试下一个（目前仅 lrclib） |

未开启 log 时，失败对 API 仍是空词降级。

## 与 Web

Web 歌词面板只展示已解析/已入库歌词；本能力保证**配置开启后**后端能填词。  
不在 Web 设置页提供完整 provider 编辑器（一期）。

## 测试

```bash
cargo test -p melo --lib lyrics
# 含 mock HTTP 成功/失败与 SSRF 校验；不依赖公网
```

## 非目标

- 第三方插件市场 / 任意 `.so`
- 默认 `online_enabled=true`
- 改播放出声语义
