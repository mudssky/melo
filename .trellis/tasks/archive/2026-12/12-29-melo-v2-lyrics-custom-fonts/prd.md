# 歌词专用字体切换与自定义字体支持（方案已确认）

## Goal

为沉浸播放页歌词（`ImmersivePlayer`）、页内/PiP 悬浮歌词（`FloatingLyricsSurface`）与 Tauri 透明桌面歌词窗（`DesktopLyricsWindow`）提供独立的字体、字重与基准字号定制能力；在不膨胀应用安装包体积的前提下，打通「本机系统字体 + 上传个人字体入 `BlobStore` + 精选开源字体按需一键拉取」三条来源，并通过通用服务端偏好接口实现全端播放页外观同步。

---

## Confirmed Design Decisions（2026-12-30 深化定稿）

### 1. 零安装包体积膨胀策略（3 条字体来源）

- **本机系统字体**：
  - 桌面端（Tauri）：在 `src-tauri` 引入纯 Rust 无系统 C 依赖的 `fontdb` 新增 `list_system_fonts` 命令，跨 Windows/macOS/Linux 枚举去重后的已安装字体家族名；
  - 浏览器端：Chromium 支持用户点击授权调用 `window.queryLocalFonts()`；Safari/Firefox 优雅降级为「常见系统字体快捷推荐 + 手动输入字体族名」。
- **自定义字体上传（复用 `BlobStore`）**：
  - 复用 `BlobKind::CustomFont`（`"custom_font"`），支持 `.woff2` / `.ttf` / `.otf` 上传，后端强制校验文件魔数（`wOF2` / `00 01 00 00` / `true` / `OTTO`）并将上传路由 `DefaultBodyLimit` 放宽至 `32 MiB`；
  - 新增 `custom_fonts` SQLite 元数据表（记录 `id`、`name`、`family`、`format`、`source`、`catalog_key`、`blob_id`、`size_bytes`、`created_at`），并将 `custom_fonts.blob_id` 接入 `BlobStore` 孤儿 GC 活跃引用集合，避免清理缓存/孤儿 Blob 时误删字体。
- **精选免费商用开源字体按需一键拉取**：
  - 后端内置 3 款 OFL 协议口碑中文字体目录（如霞鹜文楷 LXGW WenKai、思源宋体、得意黑 Smiley Sans），带白名单 URL 与 SHA-256 校验；
  - 由服务端 daemon 下载并存入 `BlobStore`（规避浏览器 CORS），支持可选镜像/代理回退与下载失败时的清晰提示（引导手动下载后上传）；拉取一次后局域网/本机全端直读不可变缓存。

### 2. 字体分发与跨窗口鉴权加载

- 后端提供不可变缓存读取端点 `GET /api/fonts/{id}/file`（正确 `Content-Type` + 强 `ETag` + `Cache-Control: public, max-age=31536000, immutable` + `304 Not Modified`）。
- 前端统一通过带 Bearer Token 的 `fetch` 拉取字体 `ArrayBuffer`（依然命中浏览器磁盘缓存），再用标准 **`new FontFace(family, buffer)` + `document.fonts.add(face)`** 动态注册，彻底规避 `@font-face { src: url(...) }` 开启鉴权后报 `401` 的问题，并支持加载中/失败态反馈。
- **跨文档窗口同步**：
  - 页内 `ImmersivePlayer` 与 `FloatingLyricsSurface` 共享主文档 `document.fonts`；
  - 浏览器 **Document PiP 独立小窗**（`FloatingLyrics.tsx`）：同步将已加载字体注册到 `pipWindow.document.fonts`；
  - Tauri **独立透明桌面歌词窗**（`DesktopLyricsWindow.tsx`）：通过 `DesktopLyricsSyncEvent` 同步歌词字体/字重配置并在桌面歌词 WebView 内加载对应字体。

### 3. 独立作用域、单皮肤覆写与全端偏好同步

- **作用域严格隔离**：仅作用于沉浸播放页歌词、悬浮歌词与桌面歌词（统一回退栈 `"<选定字体>", var(--font-sans)` 防日韩/生僻字豆腐块），绝不改变曲库工作台与表格排版。
- **单皮肤独立覆写**：沿用 `playerSkinStore.ts` 的「全局默认 + `PerSkinAppearance` 按皮肤 `null` 覆写」模型，新增 4 项可全局默认、亦可按单皮肤覆写的歌词排版参数（统一纳入 `countSkinOverrides` 计数与重置）：
  - `lyricsFontSource` / `lyricsFontFamily` / `lyricsFontBlobId`（系统字体族名或 `BlobStore` 自定义字体 ID）；
  - `lyricsFontWeight`：轻盈 `400` / 常规 `500` / 醒目 `600`；
  - `lyricsFontScale`（沉浸页歌词基准字号档位/比例，如 `小 15px / 标准 17px / 大 20px` 或连续滑块，默认 `17px` 兼容现有基准）。
- **服务端通用偏好同步**：新增轻量 `GET/PUT /api/user/preferences/{namespace}`（SQLite 存 JSON + `updated_at`），将 `player_skin` 命名空间（含皮肤、频谱与歌词字体/字重/字号）跨端持久化同步，Web 与桌面多端保持一致，并保留 `localStorage` 作为离线/首帧零闪烁本地镜像。

---

## Verification

- **Rust 单测与集成测试**：
  - `custom_fonts` 表迁移、字体魔数校验、32 MiB 大小上限校验、`BlobStore` 孤儿 GC 不误删已引用字体、不可变 `ETag`/`304` 读取；
  - `/api/user/preferences/{namespace}` 读写与更新；
  - `pnpm docs:api` 刷新 `docs/openapi/melo.openapi.json` 并通过 `pnpm docs:api:check`。
- **前端与桌面端单测**：
  - `playerSkinStore.test.ts`：覆盖歌词字体/字重/字号的全局默认、单皮肤覆写与恢复跟随全局、服务端偏好拉取合并；
  - 字体加载器单测（`FontFace` 注册缓存、失败回退、PiP 文档同步）；
  - `PlayerSkinDrawer.test.tsx`：覆盖系统字体/已上传字体/开源字体目录入口与字重/字号控件交互；
  - `src-tauri`：`list_system_fonts` 命令与 `tauri-specta` 绑定检查（`cargo check`）。
- **工程门禁与真机/浏览器实测**：
  - 全量通过 `pnpm qa`；
  - 真实浏览器核验：上传自定义字体 → 沉浸页/悬浮歌词/PiP 小窗立即生效且曲库排版不受影响 → 刷新页与开启鉴权下正常加载 → 清理孤儿 Blob 不误删已上传字体。

---

## Checklist（前置依赖 `12-29-melo-v2-media-storage-blob-strategy` 已归档）

- [x] 确认零体积膨胀 3 条字体来源策略、单皮肤独立覆写、通用偏好跨端同步与字重/字号一体化范围
- [x] 新增 SQLite 迁移（`custom_fonts` 与 `user_preferences` 表），接入 `BlobStore` 孤儿 GC 活跃引用集合
- [x] 落地后端字体 API（列表 / 魔数校验 32MiB 上传 / 删除 / 不可变 `ETag` 分发 / 精选开源字体白名单拉取）与 `/api/user/preferences/{namespace}`，同步刷新 OpenAPI 与前端 schema
- [x] 在 `src-tauri` 接入 `fontdb` 实现 `desktop_list_system_fonts` 命令并更新桌面桥接绑定
- [x] 升级 `playerSkinStore`（全局 + 单皮肤覆写歌词字体/字重/字号 + 服务端 `player_skin` 偏好同步）与带鉴权 `FontFace` 动态加载器
- [x] 接入 `ImmersivePlayer`、`FloatingLyrics`（含 Document PiP 字体注册与 Video PiP Canvas）、`DesktopLyricsWindow` 与 `PlayerSkinDrawer`（系统字体 / 上传 / 开源目录 / 字重 / 字号）
- [x] 补齐前后端单测并通过 `pnpm qa`，完成真实浏览器端到端验收

---

## Verification Evidence（2026-12-30）

- **全仓工程门禁**：在独立 worktree `/home/mudssky/.worktrees/melo-lyrics-custom-fonts`（分支 `feat/lyrics-custom-fonts`）通过：
  - `pnpm qa`：Biome format & lint 0 错误 0 警告、`tsc --noEmit` 通过、根仓 25/25 + Web 104/104（31 files）Vitest 全部通过、`cargo fmt --check` & `cargo clippy --all-targets -- -D warnings` 0 警告、`cargo nextest` 555/555（含新增 `domain::fonts` 4 条单测与 `tests/integration/fonts_api.rs` 2 条 HTTP 端到端集成测试）全部通过、`pnpm docs:api:check` OpenAPI 一致性通过。
  - `pnpm --filter @melo/web build`：Vite 8 生产构建通过。
- **真实 Chromium 端到端验证**（隔离临时端口 `127.0.0.1:38179` + 隔离 `HOME` 与临时库）：
  - 切换系统预设「霞鹜文楷」+ 字重「醒目 (600)」+ 基准字号 `21 px` → 歌词区立即生效，标题 `h2` 字体保持独立不受影响；
  - 上传真实 TrueType 字体（`DejaVuSerif.ttf`）→ 入库 `BlobStore` 并自动通过 `FontFace` 注册到 `document.fonts`（`status: loaded`），防抖后写入 `/api/user/preferences/player_skin`；
  - 精选开源目录展示 3 款 OFL 字体；
  - 清空 `localStorage` 后整页刷新 → 自动从服务端恢复自定义字体 ID、`FontFace`、字重 `600` 与字号 `21 px`；
  - 单皮肤「复古磁带」覆写字重「轻盈」出现「专属 · 1」角标；删除自定义字体后自动清理失效引用并回退默认字体；
  - 实测发现并顺手修复了多组件并发触发同一 `Document` 下 `FontFace` 重复注册竞态（增加 `inflightRegisterByDoc` 去重锁并补充并发单测）。
- **桌面端编译说明**：无头 Linux 宿主机缺少 GTK/pango 系统依赖，无法在当前环境完成 `src-tauri` 原生链接；`src-tauri/Cargo.toml`、`commands.rs`、`events.rs`、`lib.rs` 与 `apps/web/src/desktop/bindings.ts` 已按 `tauri-specta` 契约严格同步，待桌面打包机/macOS/Windows 构建时一并验证。
- **体验补修与复验（`70406fa`）**：
  - 修复系统字体预设展示本机未安装字体导致静默回退的问题：新增离屏 Canvas 字形像素指纹探测（对比 `sans-serif`/`serif`/`monospace` 基线）并扩充跨平台风格候选池，未安装字体自动过滤；
  - 修复「得意黑（`smiley-sans`）」精选目录拉取 404 问题：改为官方 Release ZIP 并在后端安全提取首选 `SmileySans-Oblique.ttf.woff2`（`1.15 MB`，带解压上限防炸弹），真机实测拉取入库与全量 `pnpm qa` 均通过，并已重新部署到本地 `melo.service`。
