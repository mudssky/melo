# Melo v2 插件宿主 API 与数据契约

> 对应 TypeScript 定义文件：`docs/plugins/melo-plugin.d.ts`。以下契约与 Melo v2 Rust 宿主保持 1:1 一致。

## 1. `manifest.json` 字段规范

```json
{
  "id": "example-source",
  "name": "Example Music Source",
  "version": "1.0.0",
  "description": "支持元数据、高清封面与逐字歌词刮削",
  "author": "your-name",
  "homepage": "https://example.com",
  "repository": "https://github.com/user/melo-plugin-example",
  "min_melo_version": "2.3.0",
  "entry": "index.js",
  "capabilities": ["metadata", "lyrics"],
  "permissions": {
    "domains": ["api.example.com", "*.cdn.example.com"]
  },
  "config_schema": [
    {
      "key": "cookie",
      "label": "平台 Cookie（可选）",
      "type": "secret",
      "required": false,
      "description": "留空使用游客态；填入后可解锁更高精度接口"
    },
    {
      "key": "preferred_region",
      "label": "地区",
      "type": "select",
      "default": "cn",
      "options": [
        { "value": "cn", "label": "中国大陆" },
        { "value": "global", "label": "全球" }
      ]
    }
  ]
}
```

- `id`：匹配 `^[a-z0-9][a-z0-9_-]{0,63}$`，安装后作为插件唯一标识与目录名。
- `entry`：相对插件目录路径，默认 `"index.js"`，禁止绝对路径与 `..`。
- `capabilities`：枚举值 `"source" | "lyrics" | "metadata" | "scrobbler" | "playlist_import"`。
- `permissions.domains`：精确域名或前导 `*.example.com`（只匹配子域，不匹配根域 `example.com`）。
- `config_schema[].type`：`"text" | "secret" | "select" | "boolean"`；`"secret"` 类型在 API 读取时脱敏返回，且宿主机自动从 `melo.log` 中打码。

## 2. 沙盒运行预算与安全限额

| 资源项 | 默认上限 | 说明 |
| --- | --- | --- |
| JS 堆内存 | 16 MiB | 超出直接中断并报 `Execution` |
| JS 调用栈 | 512 KiB | 防止无限递归 |
| 单次调用超时 | 10 秒 | 中断处理器 + `tokio::time::timeout` 双保险 |
| HTTP 响应体 | 8 MiB | 超限截断报错 |
| HTTP 速率 | 60 req / min | 单插件滑动窗口限流 |
| HTTP 重定向 | 禁用 | 防止 302 绕过域名白名单 |
| `melo.cache` 单值大小 | 64 KiB | 单插件最多 256 个 key |
| `melo.codec` 解压上限 | 8 MiB | 防止 zlib/gzip 压缩炸弹 |

## 3. 宿主机全局对象 `melo`

### 3.1 `melo.http.fetch(input, init?)`

```ts
interface BridgeHttpRequest {
  url: string
  method?: 'GET' | 'POST' | 'PUT' | 'DELETE' | 'PATCH' | 'HEAD'
  headers?: Record<string, string>
  body?: string
  timeout_ms?: number
  response_as_base64?: boolean
}

interface BridgeHttpResponse {
  status: number
  ok: boolean
  headers: Record<string, string>   // 键名统一小写
  set_cookies: string[]             // 保留全部多条 Set-Cookie 原值
  body: string                      // response_as_base64=false 时为 UTF-8 文本
  body_base64?: string              // response_as_base64=true 时为 Base64
}
```

### 3.2 `melo.config`

- `melo.config.get(key: string): string | boolean | null` — 读取用户在宿主配置好的值（未填写时回落到 `config_schema[].default`，仍无则返回 `null`）。
- `melo.config.all(): Record<string, string | boolean>` — 读取当前插件全部有效配置浅拷贝。

### 3.3 `melo.cache`（按插件隔离的 SQLite KV 持久化缓存）

- `await melo.cache.get(key: string): Promise<string | null>` — 未命中或已过期返回 `null`。
- `await melo.cache.set(key: string, value: string, ttlSeconds?: number): Promise<void>` — 写入字符串（建议 JSON 序列化后存入），单值上限 64 KiB。
- `await melo.cache.delete(key: string): Promise<void>` — 删除指定键。

### 3.4 `melo.crypto`（纯 Rust 实现）

所有二进制入参支持以下编码声明：`"utf8"`（默认）、`"hex"`、`"base64"`；返回值按 `output_encoding` 指定（默认 `"hex"` 或 `"base64"`，见各方法说明）：

- `melo.crypto.md5(input: string, inputEncoding?: 'utf8' | 'hex' | 'base64'): string` — 返回小写 32 位 hex。
- `melo.crypto.sha1(input: string, inputEncoding?: 'utf8' | 'hex' | 'base64'): string` — 返回小写 40 位 hex。
- `melo.crypto.sha256(input: string, inputEncoding?: 'utf8' | 'hex' | 'base64'): string` — 返回小写 64 位 hex。
- `melo.crypto.hmacSha256(key: string, data: string, opts?: { keyEncoding?: Encoding; dataEncoding?: Encoding; outputEncoding?: 'hex' | 'base64' }): string` — 默认返回 hex。
- `melo.crypto.aesEncrypt(opts)`:

  ```ts
  interface AesOptions {
    mode: 'ecb' | 'cbc'
    data: string
    key: string
    iv?: string                      // cbc 必填（16 字节）
    padding?: 'pkcs7' | 'none'       // 默认 pkcs7
    dataEncoding?: 'utf8' | 'hex' | 'base64'   // 默认 utf8（解密时默认 base64）
    keyEncoding?: 'utf8' | 'hex' | 'base64'    // 默认 utf8
    ivEncoding?: 'utf8' | 'hex' | 'base64'     // 默认 utf8
    outputEncoding?: 'hex' | 'base64' | 'utf8' // 加密默认 hex，解密默认 utf8
  }
  ```

- `melo.crypto.aesDecrypt(opts: AesOptions): string` — 支持 AES-128 / AES-192 / AES-256。
- `melo.crypto.des3Decrypt(opts)`:

  ```ts
  interface Des3DecryptOptions {
    data: string
    key: string                      // 24 字节密钥
    iv?: string                      // cbc 模式必填（8 字节）
    mode?: 'ecb' | 'cbc'             // 默认 ecb
    variant?: 'standard' | 'qq_qrc'  // 默认 standard；qq_qrc 兼容旧式 LE32 3DES
    padding?: 'pkcs7' | 'none'       // standard 默认 pkcs7，qq_qrc 默认 none
    dataEncoding?: 'hex' | 'base64'  // 默认 hex
    keyEncoding?: 'utf8' | 'hex' | 'base64' // 默认 utf8
    ivEncoding?: 'utf8' | 'hex' | 'base64'
    outputEncoding?: 'base64' | 'hex' | 'utf8' // 默认 base64
  }
  ```

- `melo.crypto.randomHex(bytes: number): string` — 生成密码学安全的随机小写 hex 字符串（`1..=256` 字节）。
- `melo.crypto.uuid(): string` — 生成 UUID v4 字符串。

### 3.5 `melo.codec`

- `melo.codec.base64Encode(input: string, inputEncoding?: 'utf8' | 'hex'): string`
- `melo.codec.base64Decode(base64: string, outputEncoding?: 'utf8' | 'hex'): string`
- `melo.codec.zlibInflate(input: string, opts?: { inputEncoding?: 'base64' | 'hex'; outputEncoding?: 'utf8' | 'base64' | 'hex'; rawDeflate?: boolean }): string`
- `melo.codec.gzipDecompress(input: string, opts?: { inputEncoding?: 'base64' | 'hex'; outputEncoding?: 'utf8' | 'base64' | 'hex' }): string`

### 3.6 `melo.log(level, message)`

- `level`: `'debug' | 'info' | 'warn' | 'error'`。宿主机自动将当前插件所有非空 `secret` 配置值替换为 `[REDACTED]`。

## 4. 五类扩展点钩子契约

### 4.1 元数据与封面刮削（`capabilities: ["metadata"]`）

```ts
async function scrapeMetadata(req: {
  title: string
  artist?: string
  album?: string
  file_name_hint?: string
}): Promise<{
  candidates: Array<{
    external_id?: string        // 强烈建议填写，供两阶段 searchLyrics 精准查词
    title?: string
    artist?: string
    album?: string
    album_artist?: string
    year?: number
    release_date?: string       // 如 "2004-08-03"
    genre?: string
    track_number?: number
    disc_number?: number
    duration_seconds?: number
    composer?: string
    lyricist?: string
    arranger?: string
    language?: string
    grouping?: string
    bpm?: number
    comment?: string
    cover_url?: string          // 必须命中 permissions.domains
    cover_width?: number
    cover_height?: number
    lyrics_lrc?: string         // 若单接口直接附带 LRC 可一并返回
    confidence?: number         // 0.0 ~ 1.0
  }>
}>
```

### 4.2 歌词搜索（`capabilities: ["lyrics"]`）

```ts
async function searchLyrics(req: {
  title: string
  artist?: string
  album?: string
  duration_seconds?: number
  external_id?: string          // 两阶段精准拉取时的平台曲目 ID
  prefer_verbatim?: boolean     // 为 true 时优先返回逐字歌词
}): Promise<{
  candidates: Array<{
    id?: string
    title?: string
    artist?: string
    format?: 'lrc' | 'yrc' | 'qrc' | 'krc' | 'plain'
    verbatim_lyrics?: string    // 逐字原文（YRC / QRC / KRC 均由 Melo 前端原生渲染）
    synced_lyrics?: string      // 标准 [mm:ss.xx] 逐行 LRC（兼容内嵌/导出）
    plain_lyrics?: string       // 无时间轴纯文本兜底
    translated_lyrics?: string  // 中文/多语种译文 LRC
    romanized_lyrics?: string   // 罗马音/音译 LRC
  }>
}>
```

### 4.3 音源搜索与流解析（`capabilities: ["source"]`）

- `searchTracks({ query, artist?, album?, limit? }) => { tracks: PluginTrack[] }`
- `resolveStream({ track_id, preferred_quality? }) => { url, format, bitrate_kbps?, sample_rate?, quality?, headers?, expires_at? }`

### 4.4 外部歌单导入（`capabilities: ["playlist_import"]`）

- `importPlaylist({ url_or_id }) => { name, description?, cover_url?, tracks: PluginTrack[] }`

### 4.5 Scrobbler（`capabilities: ["scrobbler"]`）

- `scrobble({ event: 'now_playing' | 'scrobble', title, artist, album?, duration_seconds?, played_at_unix }) => { accepted, message? }`
