---
name: melo-plugin-dev
description: 开发、调试、迁移与打包 Melo v2 QuickJS 沙盒平台插件（音源、歌词、元数据/封面刮削、歌单导入、Scrobbler）。Use when 用户要求编写新的音乐平台源插件、将外部抓歌/歌词协议适配为 Melo 插件、排查插件沙盒报错、配置 manifest 权限与表单，或打包校验插件 ZIP。
---

# Melo 插件开发指南

用于指导 Agent 编写、调试与验证运行在 Melo v2 嵌入式 `rquickjs` 沙盒中的单目录/ZIP 无头 JS 插件。

## 红线与运行边界

1. **纯无头 QuickJS，零 Node/浏览器依赖**：沙盒内只有标准 ES2023 与宿主机注入的 `melo.*` 桥接对象；不存在 `require`、`fetch`、`Buffer`、`TextEncoder`、`atob`/`btoa`、`URLSearchParams`、`fs`、`process`。严禁引入需要 Node 内置模块的库。
2. **域名白名单全覆盖**：所有经 `melo.http.fetch` 访问的接口域名，以及返回给宿主机代理下载的 `cover_url` / 音频流 `url` 域名，都必须在 `manifest.json#permissions.domains` 中显式声明（支持精确域名与 `*.example.com`，严禁 `*`）。宿主机禁止自动跟随 3xx 重定向且默认拦截私网/回环 IP。
3. **禁止扫码登录与硬编码凭据**：需要用户 Cookie、API Key 或自定义代理地址时，一律通过 `manifest.json#config_schema` 声明配置项（敏感项设 `type: "secret"`），由插件通过 `melo.config.get(key)` 读取；严禁把真实 Cookie/Token 写死在代码或日志里。
4. **仓库与版权边界**：`apps/melo` 主仓库仅存放宿主引擎、SDK 类型定义与离线 Mock 示例插件；真实商业平台插件应存放在外部目录（如本地 `~/.local/share/melo/plugins/<id>` 或独立插件仓库），不要提交到 `apps/melo` 主仓。
5. **测试隔离**：验证插件写回或刮削时，只能使用隔离的临时数据目录与拷贝的测试音频样本，绝不触碰用户真实曲库。

## 标准插件包结构

```text
<plugin-id>/
├── manifest.json   # 必填：ID、版本、能力、域名白名单、可选 config_schema
└── index.js        # 必填：通过 module.exports 或 globalThis.meloPlugin 导出钩子
```

- 分发为 `.zip` 时，压缩包根目录必须是 `manifest.json` + `index.js`，或仅包含单层 `<plugin-id>/` 目录；严禁符号链接或 `..` 路径穿越。

## 开发执行流程

1. **明确能力与域名清单**
   - 确定插件实现的能力子集：`metadata`（元数据/封面刮削）、`lyrics`（歌词搜索）、`source`（音源搜索与流解析）、`playlist_import`（歌单导入）、`scrobbler`（播放上报）。
   - 列出所有 API 域名与图片/流媒体 CDN 域名，写入 `permissions.domains`。
2. **编写 `manifest.json`**
   - 校验 `id` 满足 `[a-z0-9][a-z0-9_-]{0,63}`。
   - 若插件支持可选 Cookie、区域、音质偏好等，通过 `config_schema` 声明，让宿主 UI 自动渲染配置表单。
   - 详细字段定义见 [宿主 API 与数据契约](references/host-api.md)。
3. **编写 `index.js`**
   - 使用 `module.exports = { ... }` 或 `globalThis.meloPlugin = { ... }` 导出异步函数。
   - **两阶段精准刮削**：在 `scrapeMetadata` 返回的每条候选中填好 `external_id`（平台曲目 ID）与最高清封面 `cover_url`；在 `searchLyrics(req)` 中优先检查 `req.external_id`，有值直接按 ID 拉取精准逐字/译文歌词，无值再退化为 `title + artist` 关键词搜索。
   - **游客态缓存**：设备 ID、游客 Cookie、临时 Token 用 `melo.cache.get/set(key, value, ttlSeconds)` 持久化缓存，避免每次请求重复注册。
   - **加解密与编解码**：一律调用宿主机纯 Rust 桥接 `melo.crypto.*`（MD5/SHA/HMAC/AES/3DES/随机十六进制/UUID）与 `melo.codec.*`（Base64/zlib/gzip），不要在 JS 里手写重型加解密循环。
   - 常见写法、多 Set-Cookie 解析、逐字歌词格式与 QuickJS 避坑见 [开发范式与避坑手册](references/patterns-and-pitfalls.md)。
4. **本地联调与沙盒验证**
   - 将插件放入隔离测试目录的 `plugins/<plugin-id>/`，或通过 `POST /api/plugins/install` 上传 `.zip`。
   - 调用 `POST /api/plugins/reload` 热重载，检查 `GET /api/plugins` 确认已加载且无 `failed`。
   - 依次调用 `POST /api/plugins/scrape/search`、`POST /api/plugins/scrape/resolve`（或对应能力端点）核验：
     - 候选元数据字段完整、`cover_url` 命中域名白名单且可拉取尺寸；
     - 两阶段 `external_id` 歌词命中，逐字/同步/译文格式正确；
     - 无超内存、无超时、无未授权域名报错、日志无敏感信息明文。
5. **打包交付**
   - 打包为 `<plugin-id>.zip`，用干净目录重新安装验证一次，确认零外部文件依赖即可工作。

完成条件：插件在沙盒约束下通过热重载与真实/Mock 联调，所有请求域名与返回资源域名均在 `permissions.domains` 内，敏感配置已走 `config_schema` 脱敏，且返回数据结构完全符合宿主机契约。
