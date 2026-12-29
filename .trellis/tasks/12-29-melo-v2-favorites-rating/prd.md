# 曲目喜欢与 5 星评分体系（待讨论）

## Goal

在进入 Tauri v2 桌面端开发（`12-29-melo-v2-tauri-desktop`）之前，为 Melo v2 补齐个人听歌最核心的筛选与偏好沉淀能力：**快速喜欢（❤️）** 与 **5 星评分（★ 1–5）**，并在 Web 端曲库列表、沉浸播放页、播放控制栏及搜索/智能歌单中闭环联动。

## Design Principles & Discussion Points

1. **喜欢（❤️）与 5 星评分（★）的关系**：
   - 推荐**两者并存、各自清晰**：
     - **喜欢（`is_favorite`）**：一键开关（红心），适合快速收藏/筛选「我喜欢的音乐」；
     - **5 星评分（`rating: 0..=5`，或支持半星 `0..=10`）**：精细分级，方便按 `rating>=4`、`rating=5` 筛选精选歌单与随机播放加权。
   - 待讨论：评分采用整数 `1–5` 还是半星 `0.5–5.0`？是否需要「点红心时自动默认标 4/5 星」还是两者完全独立？
2. **数据归属（不默认写回音频原文件）**：
   - **强烈建议默认只持久化在 SQLite**（如 `songs.is_favorite` / `songs.rating` / `songs.rated_at`，或独立 `song_preferences` 表按 `song_id` + 路径/指纹关联），**不默认写回 FLAC/MP3 原文件**：
     - 评分与喜欢属于高频动态个人行为，直接改写 30–50 MB 无损文件开销大，且会破坏 `read_only = true` 曲库保护与增量备份/同步快照；
     - 不同封装格式对评分标签标准不统一（ID3v2 `POPM` 的 0–255 映射、Vorbis `RATING` 0–100、MP4 `rate` 等各播放器口径不同）。
   - **后续可选兜底**：可通过 `melo db backup` 随 SQLite 备份，并预留 JSON/CSV 导出导入能力；若未来有强需求，再考虑对**非只读**曲库提供显式手动命令单向同步标签。
3. **API 与前端体验**：
   - 后端：`PATCH /api/library/songs/{id}/preference`（或 `/rating` / `/favorite`）、列表与搜索支持 `favorite:true` / `rating>=4`（SmartQuery 联动）、新增「我喜欢的音乐」虚拟/快捷入口。
   - 前端：曲库行、底栏、沉浸播放页支持一键红心与星级打分，曲库筛选栏支持按喜欢与最低星级过滤。

## Checklist

- [ ] 与用户确认评分粒度（整数 1–5 vs 半星）、喜欢与评分是否独立、是否新增默认「我喜欢的音乐」快捷视图
- [ ] 数据库 migration（SQLite 新增喜欢与评分字段及索引）
- [ ] 后端 Repository / Service / HTTP API + SmartQuery 过滤 + OpenAPI 刷新
- [ ] Web 端曲库列表、播放栏、沉浸页交互与筛选
- [ ] 单元测试、集成测试与 `pnpm qa` 全绿
