# Web 静态资源择新热加载与独立 melo-web-assets 内嵌拆包提速

## Goal

1. 将 `rust-embed` 从主 crate `melo` 中拆出为独立轻量 workspace crate（`crates/melo-web-assets`），让前端产物变更不再触发主 crate 上百个 Rust 文件全量重编，将单二进制增量构建时间压至秒级。
2. 在 `src/daemon/web_ui.rs` 中实现「内嵌产物 vs 外置 `web-dist`」按构建时间戳（`index.html` mtime 对比编译期 `MELO_EMBED_WEB_BUILT_AT_MS`）自动择新加载，同时支持零配置的 `<data_dir>/web-dist` 自动探测与显式 `daemon.web_dist_dir` 覆盖，彻底避免二进制升级后被旧外置前端遮蔽。
3. 提供本机快速单二进制构建脚本（`build:local` + `[profile.release-fast]`）与秒级原子热推前端脚本（`deploy:web`），实现改前端约 2–3 秒无重启生效。

## Acceptance Criteria

- [x] 新增 `crates/melo-web-assets`（含 `Cargo.toml`、`build.rs`、`src/lib.rs`），根 `Cargo.toml` 升级为 workspace（`members = [".", "crates/melo-web-assets"]`, `exclude = ["src-tauri"]`），根 `build.rs` 不再监听 `apps/web/dist`。
- [x] `crates/melo-web-assets` 编译期写入 `MELO_EMBED_WEB_BUILT_AT_MS`（取 `apps/web/dist/index.html` mtime 毫秒时间戳，空目录回退为 `0`），并对外提供 `get()`、`has_index()`、`built_at_epoch_ms()`。
- [x] `src/daemon/web_ui.rs` 实现纯函数择新逻辑并附带响应头 `x-melo-web-source: embedded | external`：
  - 外置目录存在 `index.html` 且其 mtime 新于内嵌时间戳时走外置目录；
  - 二进制内嵌版本更新时自动回退内嵌资源，永不被陈旧外置前端覆盖；
  - 未配置 `daemon.web_dist_dir` 时自动探测 `<config_base_dir>/web-dist`（需存在 `index.html` 且严格新于内嵌时间戳）；
  - 兼容仅含局部静态资产的显式 `daemon.web_dist_dir`（既有单测零回归）。
- [x] 新增 `[profile.release-fast]`、`pnpm build:local` 以及原子热替换脚本 `scripts/deploy-web-local.mjs`（`pnpm deploy:web`）。
- [x] 补齐择新逻辑单测与集成测试，通过全量 `pnpm qa` 及 `cargo build --profile release-fast --bin melo` / 增量重建实测验证（前端变更后 Rust 增量单二进制重建实测 9.38s，Rust 581/581、脚本 29/29、Web 129/129、`cargo-deny` 全部通过）。
