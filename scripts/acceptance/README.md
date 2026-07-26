# Acceptance smoke（HTTP 级）

固定「已运行 daemon + 最小曲库」的可重复冒烟，**不依赖 GUI / Playwright**。  
与组件单测分工：单测锁语义，本脚本锁真 daemon 集成。

默认 **安静**：不调用 `POST /api/player/play`，避免 CI/本机外放噪声。

## 准备夹具

### 1. 启动 daemon（loopback）

```bash
# 任选仓库惯用方式，例如：
melo daemon
# 或 dev 安装后的等价入口
```

默认基址：`http://127.0.0.1:38123`（与 `daemon.base_port` 对齐）。  
若端口不同，在 fixtures 里改 `MELO_BASE_URL`。

### 2. 确保库中至少 1–2 首可识别歌曲

任选其一：

```bash
# CLI 扫一个本地最小音频目录（路径按本机，勿提交绝对路径到仓库）
melo library scan /path/to/tiny-music-dir

# 或 HTTP
curl -sS -X POST "http://127.0.0.1:38123/api/library/scan" \
  -H 'Content-Type: application/json' \
  -d '{"path":"/path/to/tiny-music-dir"}'
```

查 song id：

```bash
curl -sS "http://127.0.0.1:38123/api/library/songs?limit=5" | python3 -m json.tool
```

### 3. 写本地 fixtures

```bash
cp scripts/acceptance/fixtures.env.example scripts/acceptance/fixtures.env
# 编辑 MELO_SONG_ID / 可选 MELO_SONG_ID_2
```

`fixtures.env` 已被 `scripts/acceptance/.gitignore` 忽略，勿提交。

若 daemon 开启了 `auth.enabled`，设置：

```bash
MELO_API_TOKEN=your-token
```

## 运行

```bash
# bash + curl + python3（macOS / Linux）
./scripts/acceptance/smoke-playback.sh
echo $?   # 期望 0

# 或 Node ≥18（Windows 友好）
node ./scripts/acceptance/smoke-playback.mjs
```

成功时最后一行类似：

```text
OK acceptance smoke-playback finished against http://127.0.0.1:38123
```

## 剧本步骤

| STEP | 调用 | 断言要点 |
|---|---|---|
| 1-health | `GET /api/system/health` | `code=0`，有 `status` / `instance_id` |
| 2-queue-clear | `POST /api/queue/clear` | `queue_len=0` |
| 3-queue-add | `POST /api/queue/add` | `queue_len≥1` |
| 4-queue-select | `POST /api/queue/select {index:0}` | 有 current；**不要求** `playing` |
| 5-skip-next | `POST /api/player/skip-next` | 需 `MELO_SONG_ID_2`；不要求 playing |
| 6-player-mode | `POST /api/player/mode` | 回写 `repeat_mode` / `shuffle_enabled` |
| 7-player-status | `GET /api/player/status` | queue / mode 字段齐全 |

失败输出形如：

```text
FAIL [STEP 1-health] HTTP 000 GET /api/system/health ...
```

退出码 **非 0**。

## 安全

- 默认 **拒绝非 loopback** host（`localhost` / `127.0.0.1` / `::1` 以外）。
- 仅当显式 `MELO_SMOKE_ALLOW_REMOTE=1` 才允许远端（危险，生产勿开）。

## 负例自检

```bash
# daemon 未起 / 错误端口
MELO_BASE_URL=http://127.0.0.1:9 MELO_SONG_ID=1 ./scripts/acceptance/smoke-playback.sh ; echo $?

# 非 loopback 应直接拒绝
MELO_BASE_URL=http://example.com:38123 MELO_SONG_ID=1 ./scripts/acceptance/smoke-playback.sh ; echo $?
```

## 环境变量

| 变量 | 说明 |
|---|---|
| `MELO_BASE_URL` | daemon 基址，默认 `http://127.0.0.1:38123` |
| `MELO_SONG_ID` | **必填**，库内 song id |
| `MELO_SONG_ID_2` | 可选，用于 skip-next |
| `MELO_SONG_PATH` / `_2` | 可选 path 占位 |
| `MELO_SONG_TITLE` / `_2` | 可选 title |
| `MELO_API_TOKEN` | 可选 Bearer |
| `MELO_SMOKE_ALLOW_REMOTE` | `1` 才允许非 loopback |

## 非目标

- 不替代 `pnpm qa`
- 不做 Playwright / 浏览器 E2E
- 不改产品 API；只消费已有路径
