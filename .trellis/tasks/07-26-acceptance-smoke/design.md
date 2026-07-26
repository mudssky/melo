# 设计：验收冒烟

## 方案
**HTTP 冒烟优先**（curl/fetch），不依赖 GUI：
1. `GET /api/system/health`
2. `POST /api/queue/clear`
3. `POST /api/queue/add` 或 insert（需夹具 song_id）
4. `POST /api/queue/select` 或 play
5. `POST /api/player/skip-next`
6. `POST /api/player/mode` 抽样
7. `GET /api/player/status` 断言字段

夹具：测试 DB 或开发者本机已扫库的 id 列表文件（gitignore）。

## 与 hardening 关系
hardening 锁单测；smoke 锁真 daemon 集成。

## 安全
默认只打 loopback；拒绝无提示打生产。
