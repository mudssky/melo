# Web 端全链路缓存盘点与首屏加载务实优化评估

## Goal

基于当前仓库真实代码，盘点 Web 端在**封面、歌词、音频流、静态资源与首屏加载**五个维度的缓存与性能现状，按「工具类自托管应用」的务实原则分步实施**低成本、高收益**的 4 项轻量优化，每步独立提交并记录前后实测对比。

## 分步实施与前后基准对比（分支 `feat/web-perf-cache-polish`）

### Step 1：后端 HTTP Gzip / Brotli 响应压缩（commit `07eb422`）

- **改动**：`Cargo.toml` 启用 `tower-http` 的 `compression-gzip` + `compression-br`；`src/daemon/server.rs` 挂载 `CompressionLayer` 与 `CompressibleTextPredicate`，仅压缩 `>= 256 B` 的文本/JS/CSS/HTML/JSON/SVG，明确跳过 `206`/`304`/`204`、`no-transform`（音频流）、`text/event-stream`（SSE / MCP）及图片二进制。
- **前后实测对比**：
  - 首屏 JS 传输体积（`index-*.js`）：**`832,714 B (813.2 KB)` → `233,911 B (228.4 KB)`（gzip，直降 71.9%）**；
  - 集成测试验证：`bundle.js` 在 `Accept-Encoding: gzip` / `br` 下体积缩减 80%+，而 `cover.png` 与带 `no-transform` 的音频流严格保持原样不压缩；`cargo deny check` 全绿。

### Step 2：低频重视图、抽屉与桌面桥接 `React.lazy` 拆包（commit `1957ded`）

- **改动**：`apps/web/src/App.tsx` 将 `AlbumsView`、`ListeningStatsView`、`PluginsView`、`AudioSettingsView`、`ImmersivePlayer`、`FloatingLyrics`、`TagEditorDrawer`、`SongFootprintDrawer`、`CommandPalette`、`MiniPlayer`、`DesktopRuntimeBridge` 改为 `React.lazy` 按需加载；抽屉/沉浸页首次打开后常驻，完整保留退场动效；Web 浏览器零加载 Tauri 桌面桥接与迷你播放器代码。
- **前后实测对比（`pnpm web:build`）**：
  - 主入口 JS（未压缩）：**`832.71 kB` → `570.03 kB`（-262.68 kB，降幅 31.5%）**；
  - 主入口 JS（gzip 后）：**`236.42 kB` → `169.99 kB`（-66.43 kB，降幅 28.1%）**；
  - 按需拆分出的重模块：`CommandPalette` (`71.4 kB`)、`ImmersivePlayer` (`59.2 kB`)、`AudioSettingsView` (`55.7 kB`)、`AlbumsView` (`22.7 kB`)、`TagEditorDrawer` (`13.2 kB`)、`ListeningStatsView` (`11.2 kB`)、`FloatingLyrics` (`10.4 kB`) 等。
  - **两步叠加总收益**：直连内置服务时首屏 JS 实际网络传输量从 **`832.7 kB`** 降至 **`170.5 kB`（累计减少 79.5%）**。

### Step 3：歌词查询统一 `useSongLyrics` 长缓存 Hook（commit `8750d2e`）

- **改动**：新增 `apps/web/src/features/player/useSongLyrics.ts`（`staleTime: 5 * 60_000`，`gcTime: 30 * 60_000`，统一 key `['song-lyrics', songId]`），收口 `ImmersivePlayer`、`FloatingLyrics`、`MiniPlayer`、`DesktopRuntimeBridge` 四处重复查询；编辑或写回歌词仍由既有 `invalidateQueries` 即时刷新。
- **验证**：`useSongLyrics.test.tsx` 验证同曲切走再切回在 `staleTime` 内 `fetch` 仅调用 1 次（0 重复协商请求）。

### Step 4：歌曲封面换图防 24h 旧缓存穿透

- **改动**：`apps/web/src/api/client.ts` 新增单调递增的封面版本戳（`bumpSongArtworkRevision`，`sessionStorage` 轻量持久化最近 64 条）；未换图歌曲 URL 保持完全不变，继续命中 24 小时浏览器磁盘缓存；在 `TagEditorDrawer` 更换单曲/目录封面或 `StorageCachePanel` 批量回写后立即递增版本戳，为 `buildSongArtworkUrl` 附带 `&v=<rev>` 瞬间穿透旧缓存。
- **验证**：`client.test.ts` 验证单曲隔离穿透、其他曲目 URL 不变以及全局刷新单调递增。

## 明确不做（避免过度工程）

- 不做 SSR / 复杂预渲染；
- 不做 ServiceWorker 离线壳 / Web 端 IndexedDB 音频池（离线能力归 Tauri 桌面端）；
- 不做激进预拉全库数据。

## 验收清单

- [x] Step 1：后端启用 Gzip/Brotli 压缩并排除音频流、图片与 SSE，`cargo deny` 与集成测试通过
- [x] Step 2：低频页面与抽屉按需 `React.lazy` 拆包，`pnpm web:build` 首屏入口体积下降 31.5%
- [x] Step 3：抽取 `useSongLyrics` 统一 4 处歌词查询并将 `staleTime` 延长至 5 分钟，单测验证零重复请求
- [x] Step 4：歌曲封面换图/回写后自动递增版本戳穿透 24h 旧缓存，单测通过
- [x] 全量 `pnpm qa` 绿灯（合入 `master` `67961ae..7119cc9`：Biome 0 告警、TS 0 错、Vitest `24 + 76` 全过、Rust `clippy` 0 告警、`nextest` 521 passed、OpenAPI 0 漂移）
- [x] 已快进合入 `master` 并清理临时 worktree 与功能分支
