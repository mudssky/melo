# 实施：一键验收冒烟

## 依赖
- 上游：`07-26-web-playback-hardening`、`07-26-api-contract-ci` 接口语义稳定（可并行写脚本，合并前对真 daemon 跑通）。
- 运行：本机已起 daemon（默认 `http://127.0.0.1:38123`），库中至少 1–2 首可播 song。
- 工具：bash+curl 或 node≥18；不强制 Playwright。

## 步骤
1. 新建目录 `scripts/acceptance/`，加入 `fixtures.env.example`（`MELO_BASE_URL`、`MELO_SONG_ID`、可选第二 id）与 `.gitignore` 忽略 `fixtures.env`。
2. 实现 `scripts/acceptance/smoke-playback.sh`：
   - 加载 fixtures；校验 loopback；
   - 按 design 表逐步 curl + `jq`（或 python -c）断言 JSON；
   - 统一 `fail()` 打印 STEP 名。
3. （可选）`smoke-playback.mjs` 同语义，便于无 bash 环境。
4. 写 `scripts/acceptance/README.md`：起 daemon、扫最小夹具目录、导出 song_id、跑脚本、解读退出码。
5. 在 `docs/roadmap-post-web-basic.md` 加一节链接到该 README（一行即可）。
6. 本机对 dev daemon 跑通主路径；故意断 daemon / 错 song_id 验证失败信息。

## 主要文件
| 路径 | 动作 |
|---|---|
| `scripts/acceptance/smoke-playback.sh` | 新增 |
| `scripts/acceptance/smoke-playback.mjs` | 可选新增 |
| `scripts/acceptance/fixtures.env.example` | 新增 |
| `scripts/acceptance/README.md` | 新增 |
| `scripts/acceptance/.gitignore` | 新增 |
| `docs/roadmap-post-web-basic.md` | 链接 |
| `.gitignore`（根） | 若需忽略 fixtures.env |

## 验证
```bash
# 准备：daemon 已起，fixtures.env 已填
./scripts/acceptance/smoke-playback.sh
echo $?   # 期望 0

# 负例
MELO_BASE_URL=http://127.0.0.1:9 ./scripts/acceptance/smoke-playback.sh ; echo $?  # 非 0
MELO_BASE_URL=http://example.com:38123 ./scripts/acceptance/smoke-playback.sh  # 应拒绝
```
不强制全仓 `pnpm qa`（本任务无产品代码）；若改了 docs 链接，文档 diff 自审即可。

## 风险与回滚
- 脚本误依赖本机绝对路径 → 仅 env；CI 未配夹具则 skip 文档说明，不进强制 gate 除非后续另开任务。
- 回滚：删除 `scripts/acceptance/**` 即可，无 schema 影响。

## 完成定义
- [ ] README 步骤可在干净环境复现准备夹具
- [ ] 对本地已运行 daemon 主路径 exit 0
- [ ] 失败输出含明确 STEP 名
- [ ] 默认拒绝非 loopback
- [ ] 无产品源码语义变更；relatedFiles 已回填
