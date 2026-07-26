# 浏览器本地播放输出

## 状态
**planning / post-MVP · P2**（**后置于 Web 遥控**）

## 目标
实现设计 §2 的 **browser 输出**：音频在用户浏览器解码播放，而非仅遥控本机 mpv。

## In scope
- 安全的音频资源 URL / range 协议
- 与 queue 语义对齐的 browser 会话
- WebUI 播放器切换 remote vs local 模式
- 路径穿越与鉴权

## Out of scope
- 替代 library 权威（仍在 daemon）
- DRM

## 依赖
- soft：`web-player-shell` 的 UI 抽象
- 独立后端 stream API

## 验收
- [ ] 远程浏览器可出声且 daemon 可不播放
- [ ] 安全测试
