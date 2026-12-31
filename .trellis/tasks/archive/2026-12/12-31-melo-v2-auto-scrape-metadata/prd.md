# 自动刮削元数据策略与统一后台队列/定时任务中心（基于 JobLoom）

> 状态：Phase 1 与 Phase 2 全部完成并验证通过

## Goal

1. 接入已发布至 crates.io 的 **`jobloom`（`0.1.0`，`features = ["sqlite", "axum", "webui"]`）**，为 Melo v2 建立持久化优先级任务队列、批任务、定时任务调度控制面与内嵌任务中心（`/_jobloom/`），收编 `serve.rs` 中的 `library_scan` 定时扫描循环。
2. 在统一底座上为 Melo v2 建立安全可控的**自动刮削与一键批量刮削机制**：
   - **持续自动策略**绑在曲库根目录（`library_roots`），默认关闭，且支持「仅对开启后新入库曲目生效」避免误动历史老歌；
   - **高频日常批量刮削**绑在歌单 / 专辑 / 多选列表，直接创建 JobLoom Batch Run；
   - 播放时仅对已开启自动刮削范围的待补全曲目触发 `Priority::URGENT` 原地提权插队，未开启目录严格不触发。

## Confirmed Architecture & Decisions

- **依赖引入**：直接从 crates.io 引入 `jobloom = { version = "0.1.0", features = ["sqlite", "axum", "webui"] }`（与 Melo 现有 `sqlx 0.9`、`axum 0.8`、`tokio 1`、`edition 2024` 完全一致）。
- **SQLite 落库隔离**：使用独立 `jobloom.db`（存放于 Melo 主库同级数据目录），与 Melo 曲库读写完全解耦、零写锁竞争；支持优雅停机排空与 WAL 收口。
- **鉴权与挂载**：`/_jobloom/` 挂载在 Melo 现有 `auth_middleware` 与 `origin_guard` 保护层之后；通过 `OpsService::new(loom).with_writes().with_authorizer(...)` 与 `WebUiService::new(ops).with_permissions([Permission::Control, Permission::Replay])` 暴露同源控制面；Melo 前端在设置/维护区域提供内嵌 `iframe`（`/_jobloom/?layout=embed&theme=<light|dark>&lang=zh-CN`）。
- **触发与绑定分工**：
  - **曲库目录（持续自动）**：`library_roots` 新增 `auto_scrape_enabled`（默认 `0`）及可选 `auto_scrape_imported_after`（仅针对开启后新入库曲目），增量扫描完成后按规则自动入队。
  - **歌单 / 专辑 / 多选（按需批量）**：前端一键触发 JobLoom `Batch Run`，后台低速并发执行，可暂停/恢复/重跑失败项。
  - **播放插队边界**：严格仅对已开启自动刮削范围且待补全/未锁定的曲目原地提权插队；未开启目录严格不触发。
- **写入与安全护栏**：
  - 高置信度（标题 + 艺人/时长交叉印证 + 版本冲突惩罚）按 `only_empty` 自动落盘；中/低置信度进入 `needs_review` 待复核队列；人工编辑/刮削保存后置 `scrape_locked = 1` 永久保护。
  - 纯音乐首版做 L1（插件 `instrumental` 信号 + 启发式 + 一键标记）；ONNX 人声检测独立保留在 P3 任务 `12-31-melo-v2-vocal-instrumental-detection`。

## Phased Delivery Plan

### Phase 1：JobLoom 底座 + 内嵌任务中心 + `library_scan` 定时任务收编

- [x] 在 `Cargo.toml` 引入 `jobloom = { version = "0.1.0", features = ["sqlite", "axum", "webui"] }`。
- [x] 在 `AppState` / `daemon` 初始化独立 `jobloom.db` 的 `JobLoom` 实例、注册 `library_scan` 任务与 Schedule，并对接 `serve.rs` 优雅停机排空。
- [x] 将 `serve.rs` 原本手工 `tokio::time::interval` 的定时增量扫描逻辑收编为 JobLoom Schedule；当设置页通过 `PUT /api/system/runtime-config` 修改 `scan_interval_minutes` 时同步更新/暂停/恢复 Schedule，保持零重启热生效；保留 `scan_on_startup` 启动后自动增量扫描。
- [x] 在 `daemon/server.rs` 受鉴权保护的路由中挂载 `/_jobloom/`（`OpsService` + `WebUiService`），不污染匿名健康检查，且正确配合 `origin_guard` 与 `auth_middleware`。
- [x] 在 Melo Web 设置/维护页接入内嵌任务中心视图（`iframe` 加载 `/_jobloom/?layout=embed&theme=...&lang=zh-CN`，同步 Melo 主题并支持新窗口打开独立控制台）。
- [x] 补齐 Rust 后端测试（`/_jobloom/` 鉴权拦截、已授权访问 Ops 健康/调度接口、Schedule 热更新与手动 Run Now 触发）与前端构建/单测。

### Phase 2：自动刮削闭环与歌单批量刮削

- [x] SQLite 迁移：`library_roots` 增加 `auto_scrape_enabled` / `auto_scrape_imported_after`，`songs` 增加 `auto_scrape_status` / `scrape_locked` / `is_instrumental` / `last_scraped_at` 等字段及待复核记录缓存。
- [x] 加固 `src/domain/plugin/scrape.rs::compute_match_score`（证据充分性门槛 + Live/Remix/翻唱版本冲突惩罚）。
- [x] 注册 `auto_scrape_song` 队列与 `auto_scrape_enqueue` 调度任务；实现歌单/专辑/多选一键发起 JobLoom Batch Run 接口与前端入口。
- [x] 播放触发 `Priority::URGENT` + `dedup_key` 原地提权插队（严格遵守目录开启边界）与「待复核」列表 + 纯音乐 L1 标记。
