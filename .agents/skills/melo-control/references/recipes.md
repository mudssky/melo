# Melo Agent 可复制配方

所有示例默认机器可读：加 `--format json`。先确保 daemon 可用。

```bash
melo daemon status --json || melo daemon start
```

---

## 配方 1：点歌不出声（search → add → select）

目标：把某曲放进队列并设为 current，**不**启动服务器出声。

```bash
# 1) 搜库
melo library search "blue bird" --format json
# 记下 items[].id → SONG_ID

# 2) 入队（改 queue 列表，仍不出声）
melo queue add "$SONG_ID" --format json

# 3) 静默选中（改 current，starts_server_audio=false）
# INDEX 为队列中的目标下标（以 queue show / 返回快照为准）
melo queue show --format json
melo queue select "$INDEX" --format json
```

MCP 等价 tool 名：`library.search` → `queue.add` → `queue.select`。

**禁止：** 用 `next`/`prev` 循环「点」到目标曲。

---

## 配方 2：扫库并等待完成（scan → tasks wait）

目标：扫描目录入库，等待 runtime task 结束，**禁止**盲 sleep。

```bash
# 1) 启动扫描（可能异步）
melo library scan "/path/to/Music" --format json

# 2) 可选查看当前任务
melo tasks show --format json

# 3) 等待完成/失败/空闲
melo tasks wait --timeout-ms 300000 --interval-ms 300 --format json
# 成功：exit 0；可能 reason=idle 或 task.phase=completed
# 失败：exit 1；超时：exit 1 且 message 含 timeout
```

并行增强（另一终端或后台）：

```bash
melo watch --events library --max-events 5
# 可见 scan_completed 等 NDJSON 行
```

MCP：`library.scan` → `tasks.wait`（watch 请用 CLI）。

---

## 配方 3：搜库入队并出声播放（search → add → play）

目标：用户明确要求「放出来听」。

```bash
melo library search "aimer" --format json
# SONG_ID=…

melo queue add "$SONG_ID" --format json

# 显式出声：play（或 queue play / next，视场景）
melo play --format json
# 若需从队列某 index 出声起播，用 catalog 中 queue.play 对应 CLI（若已暴露）
```

确认 catalog：

```bash
melo tools --format json | jq '.tools[] | select(.name=="play" or .name=="queue.play") | {name, starts_server_audio, cli}'
```

**与配方 1 的差：** 最后一步必须是 **出声** 命令，且应在对用户说明后执行。

---

## 配方 4（附加）：恢复现场 + 读歌词

```bash
melo bootstrap --format json | jq '.runtime, .default_playback_mode'
melo status --format json
# 若有 current_song_id：
melo track content --song-id "$SONG_ID" --format json
```

---

## 配方 5（附加）：静默 skip

```bash
# 仅推进 current，不出声
melo player skip-next --format json
melo player skip-prev --format json
```

对比：

```bash
# 会出声
melo next --format json
melo prev --format json
```
