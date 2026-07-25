# WebUI 播放器壳 — 设计（APlayer 核心）

## 体验 SoT
见父级 [`../07-25-web-frontend/design-system.md`](../07-25-web-frontend/design-system.md)。

## 组件结构
```
PlayerBar
├── CoverArt (64–80px, square)
├── Meta (title, artist; 单行 ellipsis)
├── SeekBar (range + buffered 可选)
├── Time (elapsed / duration, tabular-nums)
├── Controls
│   ├── PlayModeToggle
│   ├── Prev / PlayPause / Next
│   ├── VolumeControl
│   └── ListToggle → QueueSheet
└── (mini collapse control)
```

## 交互细节
- PlayPause：主色圆形/圆角方块，accent `#EA4C89`
- Seek：拖动中显示预览时间；mouseup/touchend 才 `POST seek`
- WS 更新 progress；拖动中忽略回写抖动
- QueueSheet：自底向上展开，当前曲左侧 accent 竖条 + 字重 600
- 快捷键（可选）：Space play/pause（焦点不在 input 时）

## 无障碍
- 所有控件 button/range
- aria-label 动态
- 键盘调节音量与进度

## 非目标
- HTMLAudioElement
- 歌词滚动一期可 stub
