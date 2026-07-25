# 库与歌单变更 WebSocket 广播

## 状态
**planning / post-MVP · P2**

## 目标
解除设计 §11「一期 WS 只推播放」限制，向 TUI/Web 推送 library/playlist 变更。

## In scope
- 事件类型：scan_completed、playlist_mutated、song_updated…
- 频道设计（复用连接或新 path）
- Web/TUI 订阅适配
- 无订阅方时零成本

## Out of scope
- 多 daemon 集群

## 与 Web 关系
多标签 Web 与 TUI 同时打开时避免傻轮询；Web 可先轮询，本任务后升级。

## 验收
- [ ] 一端改歌单，另一端收到事件
- [ ] 播放 WS 回归通过
