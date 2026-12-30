# Melo 插件开发范式与避坑手册

## 1. QuickJS 环境常见坑位

| 坑位 | 表现 | 正确做法 |
| --- | --- | --- |
| 使用 `URLSearchParams` / `URL` | `ReferenceError: URLSearchParams is not defined` | 自己写 5 行 `encodeQuery(params)`，使用内置 `encodeURIComponent` |
| 使用 `atob` / `btoa` / `Buffer` | `ReferenceError` | 使用 `melo.codec.base64Encode` / `melo.codec.base64Decode` |
| 从 `resp.headers['set-cookie']` 拆多个 Cookie | 后面的同名 Header 会覆盖前面的，丢失关键 Cookie | 一律遍历 `resp.set_cookies` 数组提取 `name=value` |
| `cover_url` 指向未授权 CDN 域名 | 搜索能返回候选，但宿主预览/下载封面报 `plugin permission denied` | 把所有可能返回的封面图床域名（如 `*.music.126.net`、`y.gtimg.cn`）加入 `permissions.domains` |
| 依赖 HTTP 302 自动跳转 | 宿主机禁用重定向，直接返回 `status: 302` | 检查 `resp.status` 与 `resp.headers.location`，必要时校验域名后二次显式 `melo.http.fetch` |
| 返回未清空的 `null` / `NaN` 数值字段 | Rust 强类型反序列化报 `plugin contract error` | 缺失字段直接省略或设 `undefined`，数值先用 `Number.isFinite(n)` 校验，整数用 `Math.round` / `Math.trunc` |
| 每次调用都走一遍游客注册接口 | 触发平台限流或耗尽 10 秒超时 | 用 `melo.cache.get/set` 缓存游客身份与 Token，设置合理 TTL（如 7 天或按接口返回过期时间） |

## 2. 推荐编码范式

### 2.1 查询参数与多 `Set-Cookie` 解析工具

```js
function encodeQuery(params) {
  const parts = []
  for (const key of Object.keys(params)) {
    const val = params[key]
    if (val === undefined || val === null || val === '') continue
    parts.push(`${encodeURIComponent(key)}=${encodeURIComponent(String(val))}`)
  }
  return parts.join('&')
}

function parseSetCookies(setCookies) {
  const jar = {}
  for (const raw of setCookies || []) {
    const first = String(raw).split(';')[0]
    const eq = first.indexOf('=')
    if (eq > 0) {
      jar[first.slice(0, eq).trim()] = first.slice(eq + 1).trim()
    }
  }
  return jar
}

function formatCookieHeader(jar) {
  return Object.keys(jar)
    .filter((k) => jar[k])
    .map((k) => `${k}=${jar[k]}`)
    .join('; ')
}
```

### 2.2 游客会话缓存模式

```js
async function getOrCreateGuestSession() {
  const cached = await melo.cache.get('guest_session_v1')
  if (cached) {
    try {
      return JSON.parse(cached)
    } catch (_) {
      // 缓存损坏时重新初始化
    }
  }
  const deviceId = `7${melo.crypto.randomHex(9)}`
  const session = { deviceId, createdAt: Date.now() }
  await melo.cache.set('guest_session_v1', JSON.stringify(session), 7 * 24 * 3600)
  return session
}
```

### 2.3 两阶段精准刮削模式（`scrapeMetadata` -> `searchLyrics`）

- 阶段 1：`scrapeMetadata(req)` 搜索曲目，把平台唯一 ID 放入 `external_id`，把最高清晰度封面 URL 放入 `cover_url`（避免返回 100x100 缩略图），并尽量填充 `album`、`album_artist`、`year`、`release_date`、`track_number`、`disc_number`、`duration_seconds`。
- 阶段 2：用户在工作台点选该候选后，宿主会携带 `req.external_id` 调用同一插件的 `searchLyrics(req)`：

  ```js
  async function searchLyrics(req) {
    if (req.external_id) {
      return fetchLyricsById(req.external_id, req)
    }
    // 兜底：当用户点“换歌词源”或独立搜词时，按 title + artist 搜索后再查词
    const found = await scrapeMetadata({
      title: req.title,
      artist: req.artist,
      album: req.album,
    })
    const top = found.candidates[0]
    if (!top || !top.external_id) return { candidates: [] }
    return fetchLyricsById(top.external_id, req)
  }
  ```

### 2.4 Melo 前端原生支持的逐字歌词格式

Melo 前端 `apps/web/src/lib/lyrics.ts` 原生解析以下逐字格式并驱动 60fps 逐字高亮：
1. **标准增强 LRC / ELRC**：`[00:12.34]<00:12.34>词<00:12.80>句`
2. **YRC 格式**：`[lineStartMs,lineDurMs](wordStartMs,wordDurMs,0)词(wordStartMs,wordDurMs,0)句`
3. **QRC 格式**：`[lineStartMs,lineDurMs]词(wordStartMs,wordDurMs)句(wordStartMs,wordDurMs)`（若平台返回 `<Lyric_1 LyricType="1" LyricContent="..."/>` XML 包裹，插件应先提取 `LyricContent` 属性再返回）
4. **KRC / 汽水逐字格式**：`[lineStartMs,lineDurMs]<wordOffsetMs,wordDurMs,0>词<wordOffsetMs,wordDurMs,0>句`（词偏移相对行起始时间 `lineStartMs`）

**最佳实践**：当接口同时返回逐字歌词与普通 LRC 时，把逐字原文填入 `verbatim_lyrics`（并标明 `format`），把普通 LRC 填入 `synced_lyrics`（若只有逐字，也可以顺手降级生成一份 `[mm:ss.xx]` 行级 `synced_lyrics` 方便音频内嵌兼容其他播放器），译文填入 `translated_lyrics`。

## 3. 最小起步模板

`manifest.json`:

```json
{
  "id": "my-metadata-source",
  "name": "My Metadata Source",
  "version": "0.1.0",
  "description": "示例元数据与歌词源",
  "author": "me",
  "entry": "index.js",
  "capabilities": ["metadata", "lyrics"],
  "permissions": {
    "domains": ["api.example.com", "cdn.example.com"]
  },
  "config_schema": []
}
```

`index.js`:

```js
async function scrapeMetadata(req) {
  const q = [req.title, req.artist].filter(Boolean).join(' ').trim()
  if (!q) return { candidates: [] }
  const resp = await melo.http.fetch(
    `https://api.example.com/search?q=${encodeURIComponent(q)}`
  )
  if (!resp.ok) {
    melo.log('warn', `search failed with HTTP ${resp.status}`)
    return { candidates: [] }
  }
  const data = JSON.parse(resp.body)
  return {
    candidates: (data.items || []).slice(0, 8).map((item) => ({
      external_id: String(item.id),
      title: item.title,
      artist: item.artist,
      album: item.album,
      year: Number.isFinite(item.year) ? Math.trunc(item.year) : undefined,
      duration_seconds: Number.isFinite(item.duration) ? item.duration : undefined,
      cover_url: item.coverUrl || undefined,
    })),
  }
}

async function searchLyrics(req) {
  if (!req.external_id) return { candidates: [] }
  const resp = await melo.http.fetch(
    `https://api.example.com/lyrics/${encodeURIComponent(req.external_id)}`
  )
  if (!resp.ok) return { candidates: [] }
  const data = JSON.parse(resp.body)
  return {
    candidates: [
      {
        id: String(req.external_id),
        title: req.title,
        artist: req.artist,
        format: data.verbatim ? 'yrc' : 'lrc',
        verbatim_lyrics: data.verbatim || undefined,
        synced_lyrics: data.lrc || undefined,
        translated_lyrics: data.tlyric || undefined,
      },
    ],
  }
}

module.exports = { scrapeMetadata, searchLyrics }
```

## 4. 本地调试与 ZIP 打包检查清单

```bash
# 1. 打包插件（从插件目录父级执行，保证压缩包内为 <plugin-id>/manifest.json）
cd /path/to/plugins-parent
zip -r my-metadata-source.zip my-metadata-source/manifest.json my-metadata-source/index.js

# 2. 上传安装到隔离测试 daemon（端口按实际替换）
curl -fsS -X POST "http://127.0.0.1:41901/api/plugins/install" \
  -H "Content-Type: application/zip" \
  --data-binary @my-metadata-source.zip

# 3. 触发搜索与两阶段解析验证
curl -fsS -X POST "http://127.0.0.1:41901/api/plugins/scrape/search" \
  -H "Content-Type: application/json" \
  -d '{"title":"晴天","artist":"周杰伦"}'

curl -fsS -X POST "http://127.0.0.1:41901/api/plugins/scrape/resolve" \
  -H "Content-Type: application/json" \
  -d '{"plugin_id":"my-metadata-source","external_id":"<id>","title":"晴天","artist":"周杰伦","cover_url":"<url>","fetch_cover":true,"prefer_verbatim":true}'
```
