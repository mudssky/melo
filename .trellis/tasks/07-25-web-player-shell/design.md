# WebUI 播放器壳 — 设计（APlayer 核心）

## SoT
父级 `design-system.md`（PlayerBar 全套 + 交互）。

## 组件结构（已在父 design）
```
PlayerBar
 CoverArt / Meta / SeekBar / Time / Controls / QueueSheet-toggle / mini-collapse
```

## 实现要点
- Zustand store `usePlaybackStore`：**只接受 WS/HTTP 权威**
  - 字段：state, position_seconds, duration, queue_index, repeat, shuffle, volume, muted
- WebSocket：连 `/api/ws/*`；自动重连指数退避
- 拖 seek：本地预览时间，松手才 POST `/api/player/seek`
- PlayPause aria-label 随 state 切换（`播放`/`暂停`）
- 进度 range `aria-valuemin/max/now`，键盘 ←/→ 调 5s
- 音量同 range；静音切换
- 封面：旋转动画（playing 时），`prefers-reduced-motion` 关闭
- mini 模式：宽度 <480 触发；只保留封面+播放+进度细条

## 降级
- WS 断 → 3s 轮询 `/api/player/status`
- daemon 断连 → ConnectionBadge 红，PlayerBar disabled

## 模式占位
- `mode: 'remote' | 'local'`（一期实现 remote；local 留空壳组件接口）

## 非目标
- HTMLAudioElement
- 歌词滚动一期（可 stub 占位）
- 频谱
