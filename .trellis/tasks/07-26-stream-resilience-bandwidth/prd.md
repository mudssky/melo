# Stream 弱网重试与带宽策略

## 状态
**planning · 体验 · P2**

## 目标
浏览器 stream 失败可恢复；给出错误提示；为限速/转码留设计位（实现以重试+Range 为主）。

## In scope
- localAudio 加载失败重试/backoff
- UI 错误
- 确认 Range 支持（已有则文档化）
- design 记录未来 transcode 钩子（本任务可不实现转码）

## Out of scope
- 服务端实时转码引擎（可另立）

## 验收
- [ ] 断流后重试或可点重试
- [ ] 用户可见错误而非静默
