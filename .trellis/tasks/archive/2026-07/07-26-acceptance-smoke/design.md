# 设计：一键验收冒烟

## 1. 目标与决策
固定 **HTTP 级** 可重复冒烟剧本，覆盖「健康 → 清队列 → 入队 → 点选/点播语义 → 跳曲 → 模式 → 读 status」。  
**不依赖 GUI / Playwright**（一期）；与 `web-playback-hardening` 的单测互补：hardening 锁组件语义，smoke 锁真 daemon 集成。

## 2. 方案
- 脚本落点：`scripts/acceptance/smoke-playback.sh`（bash + curl）为主；可选同目录 `smoke-playback.mjs`（node fetch）便于 Windows。
- 默认 `MELO_BASE_URL=http://127.0.0.1:38123`（与 `daemon.base_port` 一致）。
- 夹具：`scripts/acceptance/fixtures.env.example` → 本地 `fixtures.env`（gitignore），提供 `MELO_SONG_ID` / 可选 `MELO_SONG_PATH`。
- 每步打印 `STEP <n> <name>`；失败 exit ≠ 0，stderr 带 HTTP code 与 body 摘要。
- **安全**：拒绝非 loopback host，除非 `MELO_SMOKE_ALLOW_REMOTE=1` 显式确认。

## 3. 剧本步骤（契约对齐父 design 出声表）
| # | 调用 | 断言要点 |
|---|---|---|
| 1 | `GET /api/system/health` | 200；body 含可用标志 |
| 2 | `POST /api/queue/clear` | 200；queue 空 |
| 3 | `POST /api/queue/add` `{items:[{song_id,path?,title?}]}` | 200；queue len≥1 |
| 4 | `POST /api/queue/select` `{index:0}` | 200；current 对齐；**不要求**服务器 playing（select 默认不出声） |
| 5 | `POST /api/player/skip-next`（队列≥2 时） | 200；索引前进；仍不强制 playing |
| 6 | `POST /api/player/mode` 抽样（repeat/shuffle 合法组合） | 200；snapshot 字段回写 |
| 7 | `GET /api/player/status` | current_song / queue / mode 字段齐全 |

可选扩展（同一脚本 flag）：`playNow` 等价 `insert+select`；**不**默认调 `POST /api/player/play`（避免 CI 机器外放噪声）。

## 4. 数据与夹具
- 优先已扫库 song_id；文档说明如何用 CLI/`POST /api/library/scan` 准备最小音频目录。
- 不写死 `/Volumes/...`；路径仅经 env。

## 5. 边界 / 非目标
- 不做浏览器 E2E、不做鉴权远端（remote 树另案）。
- 不改产品 API；仅消费已有 OpenAPI 路径。
- 不替代 `pnpm qa`。

## 6. 风险
| 风险 | 缓解 |
|---|---|
| 无夹具 song_id | 启动前检查 env；失败信息指向 README |
| daemon 未起 | health 失败即停，提示 `melo daemon` / dev 启动方式 |
| 端口漂移 | 只信 `MELO_BASE_URL`，不硬编码多处 |
| 误打生产 | loopback 守卫 |
| select/skip 被误断言为 playing | 严格按出声表断言字段，不 assert state=playing |

## 7. 与 hardening / api-contract 关系
- 依赖 Wave0 接口稳定（status/queue/player 路径不漂）。
- OpenAPI 变更后 smoke 步骤表同步；`docs:api:check` 为上游门禁。
