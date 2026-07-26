# 后MVP 路线图 — 开发顺序

## 全部任务已可开工（prd + design + implement 齐全）

## 推荐 Wave 顺序

### Wave 1 — Web 可用 + 队列恢复（主线）
目标：浏览器能遥控本机 daemon 完整闭环。

1. **`07-25-web-scaffold`** （阻塞所有 web 子任务）
2. **`07-25-queue-persistence`** （可与 1 并行，纯后端）
3. **`07-25-web-library`** （依赖 1）
4. **`07-25-web-playlist-queue`** （依赖 1、软依赖 3）
5. **`07-25-web-player-shell`** （依赖 1；APlayer 壳核心）
6. **`07-25-web-settings-i18n`** （依赖 1；可并行于 5）
7. **`07-25-ws-library-playlist-broadcast`** （可与 5/6 并行；Web 实时性增强）

→ 里程碑：**WebUI MVP（仿 APlayer 遥控）可演示**

### Wave 1.5 — 桌面壳（Web MVP 后）
7b. **`07-25-desktop-tauri-shell`**（依赖 web-scaffold + web-settings-i18n）

→ 里程碑：**装一个 .app 就能用**

### Wave 2 — 内容与终端增强
8. **`07-25-online-lyrics-lrc`**
9. **`07-25-cover-blob-storage`**
10. **`07-25-tui-cover-art`** （依赖 9）

### Wave 3 — 浏览器出声
11. **`07-25-browser-local-playback`** （依赖 web-player-shell）

### Wave 4 — 生态（可长线）
12. **`07-25-plugin-system-wasm`**
13. **`07-25-db-query-and-import-cli`**

## 并行度建议
- Wave 1 中：scaffold 必须先；之后 library / playlist-queue / player-shell / settings 可 2–3 路并行（按 Orca worktree 模式）
- 后端任务（queue-persistence / ws-broadcast）独立 worktree，不阻塞 Web

## 启动方式
```bash
python3 ./.trellis/scripts/task.py start 07-25-web-scaffold
# 完成后依次 start 下一项
```
默认不自动开工；每项需用户确认。

## 取消项（已归档，不在顺序内）
- auto-tag-musicbrainz / beets-query-compat / beets-template-compat
