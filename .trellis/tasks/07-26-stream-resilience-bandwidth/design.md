# 设计：Stream 韧性与带宽预留

## 1. 方案决策

| 层 | 决策 |
|---|---|
| 客户端 | **主修复面**：`HTMLAudio`/`fetch` 错误 → retry → UI |
| 服务端 | 保持 Range；不在本任务做转码 |
| 带宽 | 预留 query `max_bitrate` **忽略但 200**（前向兼容）或仅文档 |
| 鉴权 | stream 带 token（web-auth 约定）；重试须附带同一凭证 |

## 2. 客户端状态机

```
idle → loading → playing
         │ error
         ▼
      retrying (n < max) → loading
         │ n >= max
         ▼
      failed (UI CTA retry → loading)
```

- 切歌/卸载：取消进行中的 retry timer  
- 与 `web-playback-hardening`：不抢状态机所有权；只扩错误分支  

## 3. 服务端

- 审计 `library_stream.rs`：206 Partial Content、416、路径穿越已拒  
- 文档：客户端可用 Range 做 seek（浏览器常自动）  
- 未来 transcode：`StreamTranscode` trait 钩子位置注释在 stream handler（**空实现**）

## 4. UI

- 错误条文案 i18n：`streamFailed`、`streamRetry`  
- 不弹原生 alert  

## 5. 风险

| 风险 | 缓解 |
|---|---|
| 重试放大坏 token 401 风暴 | 401/403 **不重试**，直接引导 auth |
| 重试掩盖真 bug | max=3；日志一次 |
| 与 blob URL 策略冲突 | 统一在 localAudio 一层处理 |

## 6. 边界

In：local stream 错误路径、Range 确认、钩子注释。  
Out：转码二进制、CDN、P2P。
