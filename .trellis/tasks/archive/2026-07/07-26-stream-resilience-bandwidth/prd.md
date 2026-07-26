# Stream 弱网重试与带宽策略

## 状态
**planning · 体验 · P2**  
**主战场**：`apps/web` local 播放；服务端 Range 已存在则文档化确认。

## 目标
浏览器 stream 失败可恢复或可点重试；错误对用户可见；为未来限速/转码留设计钩子（**本任务不实现转码引擎**）。

## In scope
- `localAudio` / `useLocalAudio`：load error → 有限次指数退避重试（如 3 次：200ms/1s/3s）  
- 仍失败 → 错误条 +「重试」按钮  
- 确认 `GET .../stream` **Range** 行为（`src/api/library_stream.rs` 已有则写验证步骤）  
- design 记录未来 `?max_bitrate=` / transcode 钩子，实现可选只加忽略的 query 兼容  
- 日志：客户端 console 次数有限；服务端可不加指标  

## Out of scope
- ffmpeg 实时转码服务  
- 自适应 HLS 全套  
- 改出声 remote/mpv 路径（非 stream）

## 验收
- [ ] 模拟断流/404 后自动重试或手动重试至少一种可用  
- [ ] 用户可见错误，非静默停在坏轨  
- [ ] 正常好网路径无多余延迟（重试仅错误触发）  
- [ ] Range 支持有文档或测试断言  

## 与出声
仅 **local + stream**；remote 扬声器不走本逻辑。
