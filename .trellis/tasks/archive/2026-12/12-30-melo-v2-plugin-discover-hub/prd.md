# 类书源插件发现页与在线试听增强（Phase 2）

> 状态：已完成实现、双插件实测与本机部署

## Goal

在 Phase 1（`12-30-melo-v2-plugin-sources-and-metadata-workbench`）完成插件沙箱底座与聚合刮削工作台后，进一步把类书源「发现页」体验补齐，并 100% 向后兼容现有插件：

1. **可选 `discover` 能力契约**（`PluginCapability::Discover`）：支持插件按需导出 `getTopLists` / `getTopListDetail` / `getRecommendSheetTags` / `getRecommendSheets` / `getSheetDetail`，未声明 `discover` 的旧插件零改动继续工作。
2. **宿主后端 API 与封面安全代理**：新增 `/api/plugins/discover/*` 与受域名白名单约束的 `GET /api/plugins/{id}/image` 封面代理（支持同源 Cookie 与媒体票据，防 SSRF 且规避外链防盗链）。
3. **宿主预制发现页 UI（侧栏一级入口「发现」）**：支持多源切换、排行榜分组与详情、推荐歌单标签筛选与分页、三段式试听降级（当前插件 `source` → 本地曲库匹配直播 → 其它已启用 `source` 插件 → 温和提示）、以及一键匹配本地曲库建为静态歌单。
4. **配套真实插件升级（`apps/melo-plugins`）**：同步在 `apps/melo-plugins` 更新 `types/melo-plugin.d.ts`、`scripts/pack.mjs` 并为游客态可用插件（`netease-cloud` / `qq-music`）补齐 `discover` 能力并打包实测。

## Acceptance Criteria

- [x] `PluginCapability::Discover` 与 5 个发现页沙盒方法在 `apps/melo` 落地并通过 QuickJS 集成测试（含封面代理白名单拦截测试）。
- [x] `GET /api/plugins/{id}/image` 接入 `media_query` 媒体票据与 `permissions.domains` 白名单校验。
- [x] OpenAPI 契约与前端 `schema.d.ts` 零漂移（`pnpm docs:api:check` 通过）。
- [x] Web 端新增一级导航「发现」与 `DiscoverView`（榜单、推荐歌单、详情曲目列表、三段式试听降级、一键匹配本地曲库建歌单），通过 `pnpm qa:ts` 与构建。
- [x] `apps/melo-plugins` 支持 `discover` 校验与打包，并为 `netease-cloud` / `qq-music` 补齐真实游客态发现页能力并安装到本机实测通过。
