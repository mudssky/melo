# 声学指纹、听歌识曲与跨格式查重（方案已确认）

## Goal

在保持默认只读保护的前提下，为 Melo 引入基于 Chromaprint 频谱特征的声学指纹能力：先交付高实用价值的「已有标签提取 + 按需指纹计算 + 跨格式查重」，再分阶段扩展至麦克风/系统音频听歌识曲。

---

## 已确认设计决策（2026-12-29 初定 · 2026-12-30 实施细化定稿）

1. **与 `audio_hash` 的职责边界**：
   - `audio_hash`（已落地）：免解码音频体内容哈希，专用于曲库搬家/改名/改标签认亲与无损歌单往返；
   - 声学指纹（本任务）：解码后基于频谱特征生成的抗压缩、抗有损转码指纹（Chromaprint），专用于跨格式查重（如识别同一首歌同时存有 FLAC 与 MP3）与听歌识曲。
2. **计算实现方式（方案 A · 纯 Rust 一体化）**：
   - 采用纯 Rust **`rusty-chromaprint` + 复用现有 `symphonia` 解码器**计算 Chromaprint 指纹，零外部 CLI 依赖（免安装 `fpcalc`）、无 C/FFI 跨平台编译负担，开箱即用。
3. **只读保护与存储边界**：
   - 扫描曲库时免费只读提取音频中已有的 `ACOUSTID_ID` / `ACOUSTID_FINGERPRINT` 标签入 SQLite；
   - 新计算的声学指纹**默认仅写入 SQLite**（独立 `song_fingerprints` 表，同时保存 AcoustID 兼容压缩字符串与本地高速比对用原始 subfingerprint 字节），绝不在自动扫描阶段改写音频原文件。
4. **交付范围（1A · Phase 1 完整闭环）**：
   - 本次完整落地 Phase 1：数据库迁移（预留 Phase 2 所需字段）+ 扫描器免费提取标签 + 后台低优先级按需计算任务（按 `file_mtime` 增量跳过、优先极速同步已有内嵌 `ACOUSTID_FINGERPRINT` 标签、缺失再解码计算，支持取消与进度追踪）+ 跨格式查重引擎 + Web 工作台 + CLI（`melo library fingerprint` / `duplicates`）；
   - Phase 2（AcoustID 在线识别、音频片段上传与桌面端麦克风/系统音频听歌识曲）拆出独立后续任务 `12-30-melo-v2-acoustid-online-live-recognition`。
5. **查重口径与高性能算法（2A）**：
   - 统一覆盖三类重复并以徽章明确区分：`完全一致`（同 `audio_hash`）、`同 AcoustID`（同 `acoustid_id`）、`跨格式同曲 · XX%`（Chromaprint 声学指纹相似度，默认阈值 90%，支持 75%~95% 松手即时重筛），并自动标注「跨专辑」「不同艺人」语境徽章与提供一键过滤；
   - 采用「22-bit × 3 互补频带紧凑 `Vec<u64>` 排序倒排索引 + 桶内时长预筛 + 众数偏移投票 + 8 路提前中止精算 + 进程内声学边缓存」，保障千~万首级曲库百毫秒级查重与毫秒级筛选。
6. **安全分级处置（3A）**：
   - 自动按「无损优先 > 采样率/位深/码率 > 封面歌词完整度 > 收藏评分」标出「推荐保留」，支持**多选保留（Checkbox）**（可同时保留多专辑/多版本，并自动将共同保留的版本记为非重复免打扰）；
   - 只读模式下支持试听 AB 对比、标记「全部保留 / 忽略」（持久化至 SQLite `duplicate_dismissals`）、导出 JSON/CSV 重复报告与一键复制路径；
   - 非只读模式下额外解锁「安全归并清理」：绝不直接永久删除，而是将未勾选副本移入 `<data_dir>/trash/duplicates/` 隔离回收站，并可选将副本的收藏、评分、歌单引用与听歌记录事务性合并迁移至指定主保留曲目。
7. **交互入口与曲库维护弹窗升级（4A + 方案 A）**：
   - 将原「全部歌曲」页内联展开的 `LibraryRootsPanel` 升级为居中宽模态弹窗 `LibraryMaintenanceModal`（彻底消除曲目列表位移），内置「目录与扫描」与「声学指纹与查重」双 Tab；后台扫描或指纹计算进行中时，工具栏按钮显示实时进度微徽章；
   - 设置页曲库维护区域提供紧凑摘要卡 `DuplicatesSummaryCard`（覆盖率与重复统计），一键唤起专注查重工作台弹窗。

---

## Checklist（Phase 1 实施验收清单）

- [x] 确认纯 Rust `rusty-chromaprint` + `symphonia` 计算方案、只读存储边界与两阶段拆分（1A + 2A + 3A + 4A + 弹窗方案 A）
- [x] 数据库新增 `song_fingerprints` 与 `duplicate_dismissals` 表与索引，扫描器免费只读提取已有 `ACOUSTID_*` 标签
- [x] 集成 `rusty-chromaprint` 实现纯 Rust 指纹计算、后台按需计算任务管理器与高性能跨格式查重引擎（含分级安全清理与记录合并）
- [x] 补齐 HTTP API、OpenAPI 契约、前端类型与 CLI 命令（`melo library fingerprint` / `duplicates`）
- [x] 前端升级「曲库目录与扫描」为无位移居中维护弹窗（双 Tab）并交付声学指纹与跨格式查重工作台（含设置页入口）
- [x] 补齐 Rust 与 Web 单测/集成测试并通过 `pnpm qa` 与 `pnpm web:build`
