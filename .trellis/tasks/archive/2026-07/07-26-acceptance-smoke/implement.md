# 实施：一键验收冒烟

## 依赖
- 上游：`07-26-web-playback-hardening`、`07-26-api-contract-ci` 接口语义稳定。
- 运行：本机已起 daemon（默认 `http://127.0.0.1:38123`），库中至少 1–2 首可播 song。
- 工具：bash+curl+python3 或 node≥18。

## 步骤
1. [x] `scripts/acceptance/` + fixtures.env.example + .gitignore
2. [x] `smoke-playback.sh`：loopback 守卫 + STEP 日志 + curl/python 断言
3. [x] `smoke-playback.mjs`：同语义 Node 版
4. [x] `README.md`：夹具准备与负例
5. [x] `docs/roadmap-post-web-basic.md` 链接
6. [x] 负例：非 loopback 拒绝；错误端口非 0（live daemon 需本机夹具）

## 主要文件
| 路径 | 动作 |
|---|---|
| `scripts/acceptance/smoke-playback.sh` | 新增 |
| `scripts/acceptance/smoke-playback.mjs` | 新增 |
| `scripts/acceptance/fixtures.env.example` | 新增 |
| `scripts/acceptance/README.md` | 新增 |
| `scripts/acceptance/.gitignore` | 新增 |
| `docs/roadmap-post-web-basic.md` | 链接 |

## 验证
```bash
MELO_BASE_URL=http://example.com:38123 MELO_SONG_ID=1 ./scripts/acceptance/smoke-playback.sh  # exit 1
MELO_BASE_URL=http://127.0.0.1:9 MELO_SONG_ID=1 ./scripts/acceptance/smoke-playback.sh      # exit 1
# 有 daemon + fixtures 时：
./scripts/acceptance/smoke-playback.sh   # exit 0
```

## 完成定义
- [x] README 步骤可复现夹具准备
- [x] 失败输出含 STEP 名与非 0 退出码
- [x] 默认拒绝非 loopback
- [x] 无产品源码语义变更
- [ ] 对本地已运行 daemon 主路径 exit 0（依赖本机夹具；脚本已就绪）

## Implementation notes (2026-07-26)
- 剧本：health → clear → add → select → skip-next(可选) → mode → status
- 默认不调 `/api/player/play`
- 支持 `MELO_API_TOKEN` Bearer
