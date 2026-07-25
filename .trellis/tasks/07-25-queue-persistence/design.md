# Queue 持久化与会话恢复 — 设计

## 目标
daemon 重启后恢复：queue（顺序+曲目 id）、queue_index、position（尽力）、repeat/shuffle。

## 存储选型
- **SQLite 表**（与 songs 同库），优于文件：
  - 原子、易迁移、可被 db doctor 检查
- 新表 `player_session`：
  - id (singleton=1), queue_json (曲 id 数组), index, position_seconds, repeat, shuffle, saved_at

## 时机
- 变更防抖保存：queue/index/mode 变化后 500ms 写一次
- 进度：每 2s 或 seek 时写 position
- 关闭/信号：SIGTERM/SIGINT flush 一次

## 加载
- daemon 启动 bootstrap 之后、player service 初始化时读
- 校验：song_id 仍存在；缺失则过滤并记录 warn
- 可配置：`player.persist_queue = true`（默认开），关闭则纯内存

## 与现有 session recovery
- 若已有 session 恢复逻辑，合并而非重复
- doctor 增加「session 完整性」检查

## 风险
- 大 queue 序列化开销（数万首少见，按需优化）
- 跨版本 schema 迁移

## 非目标
- 多设备同步
- 浏览器侧权威
