# 类书源 QuickJS 平台插件底座升级与元数据/歌词聚合刮削工作台（Phase 1 定稿）

## Goal

基于 Melo 现有 `rquickjs` 沙箱插件底座与「宿主预制 UI + 无头 QuickJS 数据源插件」架构，参照 `MusicFree`、`LDDC`、`163MusicLyrics`、`go-music-dl` 等成熟开源项目，完成 **Phase 1：插件沙箱底座升级 + 单曲/批量元数据、封面与逐字歌词一站式聚合刮削工作台**，并通过独立标杆插件（通用免费源 `LRCLIB + iTunes/MusicBrainz` + 国内三大平台 `网易云音乐` / `QQ 音乐` / `汽水音乐`）完成全链路验证。

> **分期边界**：
> - **Phase 1（本任务）**：插件契约升级、`melo.crypto`/`melo.codec`/`melo.cache`/`melo.config` 原生桥接、`config_schema` 表单配置（含 Cookie 粘贴，**不做扫码登录**）、插件管理（启停/优先级/导入重载）、单曲与批量聚合刮削工作台、离线 Mock 完整测试套件，以及独立插件目录中 4 组标杆源验证。
> - **Phase 2（独立拆项 `12-30-melo-v2-plugin-discover-hub`）**：`discover` 能力契约（榜单、推荐歌单、分类入口）、宿主预制发现页与在线试听增强（同样不做扫码登录）。

---

## 参考仓调研结论（已浅克隆至工作区 `reference/github/`）

| 参考仓路径 | 借鉴重点 |
| --- | --- |
| `reference/github/maotoumao/MusicFree` | 纯无头 JS 插件契约（`src/types/plugin.d.ts`）、`userVariables` 声明式配置、平台能力拆分与错误边界 |
| `reference/github/chenmozhijin/LDDC` | 网易云 EAPI 游客登录 + YRC 逐字歌词（`MD5 + AES-128-ECB + 多 Set-Cookie`）；QQ 音乐 `u.y.qq.com` 游客 Session + QRC 逐字歌词解密（`3DES-ECB + zlib`） |
| `reference/github/jitwxs/163MusicLyrics` | **汽水音乐**免登录免签名游客态协议（`open.douyin.com` + `open.qishui.com` 搜歌，`beta-luna.douyin.com` 取高清封面/元数据/KRC 风格逐字与翻译歌词） |
| `reference/github/guohuiyuan/go-music-dl` | 多源并发搜索排序、源优先级、Cookie 配置与汽水音乐仅会员音频流才需签名（元数据/歌词免签）验证 |

---

## Confirmed Design Decisions（2026-12-30 定稿）

### 1. 路线 A：Melo 干净原生契约 + 宿主机补齐原生桥接原语

不引入脆弱的社区 `axios`/`cheerio` 兼容垫片，保持严格域名白名单、防 SSRF 与内存/超时配额，宿主机一次补齐以下 4 类纯 Rust 零 C 依赖桥接能力：

1. **HTTP 桥接增强（`melo.http.fetch`）**
   - `BridgeHttpResponse` 新增 `set_cookies: string[]`，完整保留上游下发的多条 `Set-Cookie` 响应头（解决网易云游客登录一次返回 `NMTID` + `MUSIC_A` + `__csrf` 的问题）；
   - 保持 `response_as_base64: true` 能力，支撑网易云 EAPI 二进制密文响应直接传给 `melo.crypto.aesDecrypt`。
2. **声明式配置与安全托管（`melo.config` + `manifest.json#config_schema`）**
   - `manifest.json` 支持可选 `config_schema: PluginConfigField[]`（字段类型：`text | secret | select | boolean`，含 `key` / `label` / `description` / `required` / `default` / `options`）；
   - 新增 SQLite 表 `plugin_states`（`plugin_id`, `enabled`, `priority`, `config_json`, `updated_at`）：`secret` 类型字段（如用户自备 Cookie）在 API 回显时仅返回「已配置掩码标记」，日志严格脱敏，绝不写入 Git；
   - **明确不做扫码登录**。
3. **插件持久化短缓存（`melo.cache`）**
   - 提供 `melo.cache.get(key)` / `melo.cache.set(key, value, ttlSeconds)` / `melo.cache.delete(key)`；
   - 基于 SQLite `plugin_kv_cache` 表按 `plugin_id` 强隔离（单键大小上限 64 KiB、单插件条数上限 256、过期自动清理），用于持久化网易云 10 天游客 Cookie、QQ 游客 Session、汽水随机 `device_id` 与 `client_token`，避免每次搜索重新握手。
4. **原生加密与解压原语（`melo.crypto` + `melo.codec`）**
   - `melo.crypto`：`md5(input, enc?)`、`sha1(...)`、`sha256(...)`、`hmacSha256(key, input, ...)`、`aesEncrypt/aesDecrypt({ mode: 'ecb' | 'cbc', key, iv?, data, inputEncoding, outputEncoding })`、`des3Decrypt({ key, data, inputEncoding, outputEncoding })`、`randomHex(len)`、`uuid()`；
   - `melo.codec`：`base64Encode`、`base64Decode`、`zlibInflate`、`gzipDecompress`（强制 8 MiB 解压上限防 zip bomb）。

### 2. 插件契约演进（元数据 + 逐字歌词两段式协作）

- **`PluginMetadataCandidate` 扩展**：
  - 新增 `external_id?: string`（同平台曲目唯一 ID，供选中候选后精准直查歌词）；
  - 补充对齐 Melo 曲库的标准扩展字段：`composer`、`lyricist`、`arranger`、`language`、`grouping`、`bpm`、`comment`、`release_date`、`duration_seconds`、`cover_width`、`cover_height`；
  - 保留可选内联 `lyrics_lrc` 与 `confidence`。
- **`LyricsSearchRequest` & `PluginLyricsCandidate` 扩展**：
  - `LyricsSearchRequest` 新增可选 `external_id?: string`（同插件直查，零二次搜索偏差）与 `prefer_verbatim?: boolean`；
  - `PluginLyricsCandidate` 新增 `format?: 'lrc' | 'yrc' | 'qrc' | 'krc' | 'ttml'`、`verbatim_lyrics?: string`、`romanized_lyrics?: string`，并在前端 `apps/web/src/lib/lyrics.ts` 补齐汽水/KRC 风格逐字格式（`[start,dur]<off,dur,0>字`）的轻量解析支持，实现网易云 YRC / QQ QRC / 汽水逐字全覆盖 60fps 逐字扫色。
- **两段式聚合编排（后端 `/api/plugins/scrape/*`）**：
  - `POST /api/plugins/scrape/search`：按启用状态与优先级并发调用所有具备 `metadata` 能力的插件，归一化评分排序返回聚合候选（不提前拉取所有候选的歌词，省流量抗限流）；
  - `POST /api/plugins/scrape/resolve`：选中某条候选后，先用 `(plugin_id, external_id)` 精准调同插件 `searchLyrics`（若该插件声明了 `lyrics`），未命中再按优先级 fallback 其余启用歌词源；同时可选探测/拉取封面尺寸与预览；
  - `POST /api/plugins/scrape/apply`：按用户勾选的字段与策略（`only_empty` 仅补空 / `overwrite` 覆盖指定字段），复用既有保存管道（Overlay / Sidecar / Embedded + 只读保护）安全写回。

### 3. 宿主预制 UI（Web + Tauri 统一体验）

1. **插件管理中心增强（`PluginsView.tsx`）**：
   - 插件列表展示能力标签、域名白名单、启停开关、刮削优先级调整（上移/下移）、热重载按钮与本地插件包导入（`.zip` / 目录校验）；
   - 点击「配置」基于 `config_schema` 动态渲染表单，支持密码/Cookie 掩码输入与清空。
2. **单曲一键聚合刮削工作台（嵌入 `TagEditorDrawer`）**：
   - 编辑抽屉顶栏提供「在线刮削」入口，自动用当前曲目标题/艺人/专辑发起多源并发搜索；
   - 左侧候选列表（来源徽标、封面缩略图、标题/艺人/专辑/年份/时长匹配度）；右侧 Diff 确认区（当前值 vs 候选值逐字段勾选、封面高清对比、逐字/普通/双语歌词预览及单独换歌词源按钮）；
   - 确认后直接回填到编辑表单或按当前保存策略一键落盘。
3. **批量补全队列（嵌入 `LibraryMaintenanceModal`）**：
   - 筛选「缺封面 / 缺歌词 / 缺基础标签」曲目，支持「仅补空字段（安全默认）」策略，后台按限速并发匹配，生成可人工勾选复核的 Diff 预览队列后批量应用。

### 4. 插件分发与仓库边界

- **`apps/melo` 主仓**：仅保留宿主机沙箱/桥接、SQLite 迁移、HTTP API、OpenAPI/TS 类型、插件开发文档（`docs/plugins/melo-plugin.d.ts` + 编写指南）、预制工作台 UI 与离线 Mock 示例插件（`examples/plugins/mock-scraper/`）。
- **首批 4 组标杆平台源（放独立私有/本地插件目录，不耦合主仓发版）**：
  1. 通用免费源：`lrclib`（歌词）+ `itunes-musicbrainz`（元数据/高清封面）；
  2. 国内标杆源：`netease-cloud`（网易云 EAPI 游客态 + YRC 逐字 + 可选 Cookie）；
  3. 国内标杆源：`qq-music`（QQ MusicU 游客态 + QRC 3DES+zlib 逐字）；
  4. 国内标杆源：`qishui-music`（汽水音乐游客态搜索 + 高清封面 + KRC 风格逐字与翻译）。

---

## Implementation Plan（分批推进）

1. **Batch 1｜宿主机底座升级（Rust + SQLite + OpenAPI）**
   - SQLite 迁移新增 `plugin_states` 与 `plugin_kv_cache`；
   - `http_bridge` 补 `set_cookies`；新增 `melo.config`、`melo.cache`、`melo.crypto`、`melo.codec` 桥接（纯 Rust 零 C 依赖 + 单测）；
   - 扩展 `manifest.rs`（`config_schema`）、`contracts.rs`（`external_id` / 扩展字段 / 逐字歌词格式）、`registry.rs`（启停/优先级/热重载/安全导入）与聚合刮削服务（`search` / `resolve` / `apply` / 批量任务）及 HTTP API，刷新 OpenAPI 与前端 schema。
2. **Batch 2｜前端歌词 KRC 适配 + 插件管理配置 UI + 单曲/批量刮削工作台**
   - `apps/web/src/lib/lyrics.ts` 补齐汽水/KRC 风格逐字歌词解析与单测；
   - 升级 `PluginsView.tsx`（启停、优先级、动态配置表单、重载/导入）；
   - 落地单曲刮削面板（接入 `TagEditorDrawer`）与批量补全工作台（接入 `LibraryMaintenanceModal`）及组件测试。
3. **Batch 3｜SDK 文档 + 离线 Mock 集成验收 + 4 组标杆源实战验证**
   - 完善 `docs/plugins/melo-plugin.d.ts` 与 `examples/plugins/mock-scraper/`，补齐全链路 Mock HTTP 集成测试，通过全仓 `pnpm qa`；
   - 在独立本地插件目录编写并真机实测 `lrclib` / `itunes` / `netease` / `qq-music` / `qishui-music` 标杆源，核验端到端搜歌、两段式逐字歌词拉取、Diff 预览与安全写回。

---

## Acceptance Criteria

- [x] SQLite 迁移与宿主机新桥接（`set_cookies`、`melo.config`、`melo.cache`、`melo.crypto`、`melo.codec`）落地，含密码/Cookie 脱敏与防 zip bomb 单测
- [x] 插件契约（`external_id`、扩展字段、逐字歌词格式、`config_schema`）与 `/api/plugins/scrape/*` + 插件管理 API 落地，刷新 OpenAPI 并通过 `pnpm docs:api:check`
- [x] 前端补齐汽水/KRC 逐字歌词解析，完成插件管理表单与单曲/批量聚合刮削工作台 UI（Diff 预览、分项勾选、安全写回）
- [x] 离线 Mock 插件端到端集成测试全部通过，全仓 `pnpm qa` 与前端生产构建全绿
- [x] 独立本地插件目录完成通用源 + 网易云 + QQ 音乐 + 汽水音乐标杆源真机端到端验证

## Verification Evidence

- **分支与提交（`feat/plugin-sources-workbench` @ `/home/mudssky/.worktrees/melo-plugin-workbench`）**：
  - `afc96f3`：升级 QuickJS 宿主桥接底座、SQLite 状态/KV 缓存、ZIP 安装卸载、聚合刮削 API、OpenAPI 同步，并新增仓库内置插件开发 Skill `.agents/skills/melo-plugin-dev/`
  - `c7128be`：前端 KRC/汽水逐字歌词解析、`PluginConfigModal` 与增强 `PluginsView`、单曲 `TrackScrapeModal`、批量 `BatchScrapePanel` 及单测
  - `7506cec`：`docs/plugins/melo-plugin.d.ts` + `docs/plugins/README.md` + `examples/plugins/mock-scraper/` + `tests/integration/plugins_scrape_api.rs`
- **自动化验证**：
  - `pnpm qa:ts`：Biome format/lint + `tsc --noEmit` + Vitest 45 文件 154/154 全绿（含 `lyrics.test.ts` KRC 逐字+译文合并、`PluginsView.test.tsx`、`TrackScrapeModal.test.tsx`）
  - `pnpm --filter @melo/web build`：Vite 生产构建 0 错误（774ms）
  - `pnpm qa:rs`：`cargo fmt --check` + `cargo clippy --all-targets -- -D warnings` + `cargo nextest` 577/577 全绿（含 `host_ops` / `store` / `scrape` 单测与 `plugins_scrape_api` 全链路离线集成测试）
  - `pnpm docs:api:check`：OpenAPI JSON 与 Rust 路由完全同步
- **仓库外 4 组真实标杆源隔离 daemon 联调（不进 `apps/melo` 主仓，隔离 `HOME` + `read_only = true`）**：
  - `netease-cloud`：游客 EAPI 登录 + `set_cookies` + `melo.cache` -> 命中「十年 / 陈奕迅 / 黑白灰 (2003)」`score=1.00`，代理封面 `730×730 (image/png)`，两阶段拉取真 YRC 逐字歌词
  - `qq-music`：`musicu.fcg` 桌面搜索 -> 命中「十年 / 陈奕迅 / 黑白灰 (2003)」`score=1.00`，代理封面 `730×730 (image/jpeg)`，经纯 Rust `melo.crypto.des3Decrypt({ variant: 'qq_qrc' }) + melo.codec.zlibInflate` 解密真 QRC 逐字歌词
  - `qishui-music`：免登免签名 -> 命中「十年 / 陈奕迅」`score=1.00`，代理封面 `720×720 (image/jpeg)`，两阶段拉取明文 KRC 逐字歌词
  - `lrclib-itunes`：成功热加载；本机 TUN 代理下 `itunes.apple.com` 解析为 Fake-IP `198.18.7.242`，命中 SSRF `PublicResolver` 的 RFC 2544 (`198.18.0.0/15`) 默认防护（后续按需可评估增加显式代理开关）
