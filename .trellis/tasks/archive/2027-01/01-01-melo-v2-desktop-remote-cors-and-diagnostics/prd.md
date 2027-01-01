# 修复桌面端连接远端自托管服务端 CORS 403 拦截与远端配置编辑/测试诊断体验

## Background

在 macOS / Windows 桌面端（Tauri）配置并切换至非本机 loopback 的自托管 Melo 服务端（如 `host = "172.22.0.1"` 或 `"0.0.0.0"`，通过反代或局域网访问）时，出现三类严重体验问题：

1. **服务端默认拦截 Tauri 桌面端 Origin（403 Forbidden）**：
   - `src/daemon/server.rs` 将 `tauri://localhost`、`asset://localhost`、`http://tauri.localhost`、`https://tauri.localhost` 绑定在 `is_dev_cors_origin()` 中，仅在 `daemon.host` 为 loopback 时（`CorsMode::DevPredicate`）放行。
   - 自托管服务端监听非 loopback 地址且未手写 `cors_origins` 时进入 `CorsMode::DenyCrossOrigin`，`origin_guard` 对所有携带 `Origin: tauri://localhost` 的请求（含 `/api/health` 与 `OPTIONS` 预检）直接返回 `403 Forbidden`，导致即便用户填对了 `MELO_API_TOKEN` 也完全无法连上。
2. **连接失败无任何诊断信息**：
   - WebView `fetch()` 在遇到 CORS 拦截、TLS 证书错误或网络不可达时只会抛出笼统的 `Failed to fetch` / `Load failed`，`DesktopRuntimeBridge` 静默切入橙色“离线只读模式”，用户既不知道是网络、TLS、401 密钥错误还是 403 跨域拦截，也不知道该如何修复。
   - 探活仅请求匿名接口 `/api/health`，未校验鉴权状态，导致 Token 填错时也不会在连通性检查中暴露。
3. **远端配置表单不可编辑、不可测试**：
   - `DesktopRemotePanel.tsx` 保存档案时硬编码 `id: ''`，已保存档案卡片缺少「编辑」与「测试连接」按钮，一旦填错地址或 Token 只能删除重建，且保存前无法验证连通性。

## Goal

1. **服务端开箱即用支持官方桌面端 Origin**：
   - 在 `src/daemon/server.rs` 拆分 `is_tauri_desktop_origin(origin)`，在 `is_cors_origin_allowed()` 中对所有模式（`DenyCrossOrigin`、`Allowlist`、`DevPredicate`）默认放行 4 个严格精确匹配的 Tauri 桌面壳 Origin（普通网页浏览器无法伪造，且业务路由仍受 Bearer Token 鉴权保护），同时保持对任意 Web 跨站 Origin、通配符、`null` 与非白名单域名（如 `tauri://other`）的严格拒绝。
2. **Rust 侧全链路远端连接诊断命令（`desktop_test_remote_connection`）**：
   - 新增 `src-tauri/src/remote_probe.rs` 与 `commands::desktop_test_remote_connection(base_url, token, webview_origin)`（通过 `tauri-specta` 导出强类型 TS 绑定）。
   - 分三步探测并输出结构化诊断（`ok`、`code`、`summary`、`detail`、`suggestion`、`http_status`、`server_version`、`latency_ms`、`auth_required`、`cors_ok`）：
     1. **直连探活**（`GET /api/health`）：校验 URL 合法性、测延迟、解析 `HealthResponse` 版本，精准区分 `invalid_url` / `tls_error` / `timeout` / `network_unreachable` / `http_error` / `not_melo_server`。
     2. **WebView Origin / CORS 兼容探测**（携带 `Origin: <webview_origin>` 探测 `OPTIONS` 预检与 `GET /api/health`）：当直连成功但带桌面端 Origin 返回 403 或缺少 `Access-Control-Allow-Origin` 时，明确判定 `cors_blocked` 并给出面向旧版服务端的可执行修复建议（升级服务端或在 `config.toml` `[daemon]` 中配置 `cors_origins`）。
     3. **鉴权校验**（`GET /api/system/me`，如有 Token 则带 `Authorization: Bearer <token>`）：精准区分 `auth_required`（服务端开启鉴权但未填 Token）、`auth_invalid`（401 Token 无效）与 `ok`（鉴权通过 / 免登模式）。
3. **运行时探活与全局离线提示透出具体原因**：
   - `offlineStore.ts` 记录当前远端连接的诊断详情（`connectionDiagnostic`），切回本机或恢复在线时自动清空。
   - `DesktopRuntimeBridge.tsx` 探活结合 `/api/health` 与 `/api/system/me`（携带 Token），一旦失败立即调用 `testDesktopRemoteConnection` 写入精准失败原因；当编辑激活中的远端档案导致 `base_url` / `token` 变化时自动重新探活。
   - `App.tsx` 顶部离线横幅在有明确诊断原因时直接展示简明原因（如 403 CORS / 401 Token 无效 / TLS 证书异常），避免仅显示笼统“暂不可达”。
4. **远端服务端设置面板交互重构（`DesktopRemotePanel.tsx`）**：
   - **支持编辑已有档案**：每个卡片增加「编辑」按钮，回填名称、地址、Token（支持显隐切换方便核对）、缓存音质/封装与 Auto LRU 上限，按原 `id` 更新；若编辑的是当前激活档案，即时同步运行时 `base_url` / `token` 并刷新探测与查询。
   - **支持保存前 & 卡片内一键「测试连接」**：新增/编辑表单内置「测试连接」按钮，各已保存档案卡片也提供独立「测试」按钮，原地展示清晰的状态反馈（延迟、服务端版本、错误原因、修复建议，CORS 403 场景提供一键复制 `cors_origins` 配置片段）。
   - **激活档案异常诊断卡片**：远端连接异常时在面板内直接展示完整诊断卡片与快捷操作（「编辑配置」「重新测试」）。

## Scope

- `src/daemon/server.rs` & `src/daemon/server/tests.rs`
- `src-tauri/src/remote_probe.rs`（新增）、`src-tauri/src/commands.rs`、`src-tauri/src/lib.rs`
- `apps/web/src/desktop/bindings.ts`（由 `export_tauri_specta_typescript_bindings` 自动生成）、`apps/web/src/desktop/bridge.ts`、`apps/web/src/desktop/offlineStore.ts`、`apps/web/src/desktop/DesktopRuntimeBridge.tsx`
- `apps/web/src/features/settings/DesktopRemotePanel.tsx` & `apps/web/src/features/settings/DesktopRemotePanel.test.tsx`（新增）
- `apps/web/src/App.tsx`

## Acceptance Criteria

- [x] `src/daemon/server.rs` 单元测试与 Axum 路由集成测试通过：非 loopback + `DenyCrossOrigin` 模式下，`Origin: tauri://localhost` 与 `http://tauri.localhost` 的 `GET /api/health`、`OPTIONS` 预检及携带 Bearer Token 的 `/api/system/me` 均正常放行并返回 `Access-Control-Allow-Origin`；普通跨站 Origin（如 `https://evil.example.com`、`tauri://other`、`http://localhost:5173`、`null`）仍被 403 拦截。
- [x] `src-tauri` 单元测试通过：`remote_probe` 覆盖连接正常、CORS 403 拦截、401 缺少 Token、401 无效 Token、非法 URL、非 Melo 服务响应等场景，`export_tauri_specta_typescript_bindings` 生成最新 `bindings.ts` 零报错。
- [x] `apps/web` 单测、类型检查与 Biome 检查通过：`DesktopRemotePanel.test.tsx` 覆盖新建/编辑档案回填与提交、保存前测试连接、卡片测试连接、CORS 403 诊断提示与配置复制按钮、编辑当前激活档案即时刷新运行时配置。
- [x] 现有全量受影响后端/桌面端/前端测试无回归。
