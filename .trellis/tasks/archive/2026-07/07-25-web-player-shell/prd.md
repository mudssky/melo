# WebUI 播放器壳与实时状态

## 状态
**planning / post-MVP** — WebUI 切片。技术栈：React + Vite + TS。

## 父级
`07-25-web-frontend` ← `07-25-melo-post-mvp-roadmap`

## 目标
全局播放底栏 + WS 同步；控制 daemon 出声。

## 依赖
硬依赖 scaffold；软依赖 queue 有曲

## In scope
- play/pause/next/prev/seek/volume UI（**可调 daemon 音量，不碰 OS 静音策略说明**）
- repeat/shuffle
- 订阅播放 WS，断线重连
- 当前曲标题/进度展示

## Out of scope
- HTMLAudioElement 本地解码
- 可视化频谱

## 验收
- [ ] Web 点播放后 status 为 playing（daemon）
- [ ] 进度随 WS 更新
- [ ] 刷新页面后能重新同步快照

## 备注
- 不实现浏览器本地解码播放  
- 更新：2026-07-25
