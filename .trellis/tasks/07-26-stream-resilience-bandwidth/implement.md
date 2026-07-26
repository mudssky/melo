# 实施：Stream 韧性

## 依赖

| 项 | 说明 |
|---|---|
| 软 | `web-auth-client`（重试带 token） |
| 软 | `web-playback-hardening`（状态机） |
| 代码 | `localAudio.ts`、`library_stream.rs` |

## 步骤

1. **审计 Range**  
   - 读 `src/api/library_stream.rs` 测；补或确认 206 测  
   - 在 implement 完成定义勾「Range 已验证」

2. **客户端重试**  
   - `apps/web/src/features/player/localAudio.ts` / `useLocalAudio.ts`  
   - 错误分类：网络/5xx 可重试；401/403/404 否  
   - 单元测假 timer 或 mock audio error

3. **UI**  
   - PlayerBar 或 toast 错误 + 重试按钮调 `retryLoad()`  
   - i18n

4. **前向兼容（可选一行）**  
   - 服务端忽略未知 query；或文档记 `max_bitrate` 未实现

5. **钩子注释**  
   - stream handler 上 `// future: transcode hook`

## 文件列表

| 路径 | 动作 |
|---|---|
| `apps/web/src/features/player/localAudio.ts` | 重试 |
| `apps/web/src/features/player/useLocalAudio.ts` | 状态 |
| `apps/web/src/features/player/PlayerBar.tsx` 等 | UI |
| `apps/web/src/i18n/**` | 文案 |
| `apps/web/**/*.test.ts` | |
| `src/api/library_stream.rs` | 注释/测 |
| 文档一句（可选） | roadmap |

## 验证

```bash
pnpm --filter web test -- localAudio
cargo test -p melo -- library_stream
# 手工：DevTools Offline 触发失败 → 恢复网络点重试
# 手工：throttle 3G 仍可播（无强制失败）
```

## 完成定义

- [ ] 失败可见 + 可重试  
- [ ] 401 不盲重试  
- [ ] Range 有测或文档证据  
- [ ] 好路径无额外强延迟  
- [ ] relatedFiles 更新  

## 非目标复查

无转码进程、无改 mpv。
