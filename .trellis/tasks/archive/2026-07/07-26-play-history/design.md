# 设计：最近播放与播放历史

## 1. 目标与决策
记录用户听过的曲子，提供「最近播放」入口与倒序列表，便于续听。  
**存储**：SQLite 新表（推荐 `play_history`），与 queue session **解耦**（不进 `PlayerSessionStore` 通道）。

## 2. 写入策略（定稿）
- **时机**：`PlayerService` 在 **current 切换且进入可播状态**（新 current_song 生效）时写入/更新。
- **去重窗口**：同一 `song_id` 在 **N 分钟内**（默认 30）只 **更新 `played_at`**，不插新行——防 skip 刷屏。
- **不采用**「必须播完才记」作为一期（短试听也希望出现在最近）；若需「有效播放≥30s」可配置，默认关闭。
- local/remote 均以 daemon 权威 current 为准（Web local 点 select 也会变 current → 记入）。

## 3. 数据模型
```
play_history(
  id INTEGER PK,
  song_id INTEGER NOT NULL REFERENCES songs(id) ON DELETE CASCADE,
  played_at TEXT NOT NULL,  -- ISO/统一时间格式
  source TEXT NULL          -- optional: queue|playlist|search|unknown
)
INDEX (played_at DESC); UNIQUE 策略用「去重窗口」应用层 或 近期同一 song 只保留一行（简单：表内每 song 一行 upsert）
```
**推荐简化**：每 `song_id` 至多一行，`played_at` 更新 → 「最近」= `ORDER BY played_at DESC LIMIT ?`。上限 500：超出删最旧。

## 4. API
- `GET /api/library/recent?limit=50` → `{ items: [{ song_id, title, artist?, played_at, ... }] }`
- 不提供删单条一期可只提供「清空历史」可选；非必须。
- OpenAPI + `docs.rs` 登记。

## 5. Web
- 库导航入口「最近播放」页：虚拟列表复用 `TrackRow`；playNow / 入队复用 `LibraryLayout` context。
- 空态文案清晰。

## 6. 隐私
- 仅本地 DB；无遥测、无云同步（跨设备是 remote 树以后的事）。

## 7. 边界
- 无听歌报告社交化、无 scrobble 网络。
- 不改出声表；列表操作仍走 playNow/add。

## 8. 风险
| 风险 | 缓解 |
|---|---|
| skip 狂点刷库 | 去重窗口 / 每歌一行 |
| 缺失 song 外键 | ON DELETE CASCADE；列表 join 过滤 |
| 写入拖慢切歌 | 异步/spawn 写库，失败只打日志 |
| 与 session restore 重复感 | UI 文案区分「队列」vs「历史」 |
