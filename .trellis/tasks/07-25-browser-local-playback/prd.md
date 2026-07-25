# 浏览器本地播放输出

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §2「daemon/browser 双输出」、§14.2  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P2

## 目标
支持在浏览器内解码播放，而不仅是遥控 daemon 本机出声。

## 范围

### In scope
- 流式或授权文件 URL 的音频传输
- browser 播放会话与 queue 语义对齐
- 与 web-frontend 集成

### Out of scope
- DRM/流媒体商业源
- 替换 daemon 作为唯一「库权威」

## 验收草案
- [ ] 远程设备浏览器可出声播放库内曲目
- [ ] 本机 daemon 可不播放（可选模式）
- [ ] 权限与路径穿越防护测试

## 可能涉及文件
- `src/api/* stream`
- `src/domain/player/*`
- `web client audio`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
