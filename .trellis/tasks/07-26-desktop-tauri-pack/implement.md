# 实施：Tauri 桌面壳打包

## 依赖
- Wave0/1 Web 主路径可用（非代码依赖，体验依赖）。
- 本机：Rust、Tauri CLI（`pnpm exec tauri`）、cargo、node/pnpm。
- 已有 `src-tauri/**`、`scripts/prepare-desktop-sidecar.cjs`。

## 步骤
1. 跑 `pnpm desktop:check` / `pnpm desktop:prepare`，记录并修复阻塞（缺 triple 二进制、conf 路径）。
2. 审计 `src-tauri/src/lib.rs`：sidecar spawn、baseURL、与 Web `getBaseUrl` 桥接（若有 invoke）。
3. 对齐默认连接：`38123` / settings 存储键；首启 health 探测失败时 UI 提示。
4. 补文档：环境前提、`desktop:dev`、`desktop:build`、未签名限制、与纯 Web 并行方式。
5. Smoke：窗口打开 → health 绿 → 库列表或最少 status；能 play 更佳但不强制外放 CI。
6. 确认 `pnpm --filter @melo/web build` 仍只服务 Web；desktop 脚本不污染 web 包默认 dev。

## 主要文件
| 路径 | 动作 |
|---|---|
| `src-tauri/tauri.conf.json` | 审计/修正 |
| `src-tauri/src/lib.rs` / `main.rs` | 连接/sidecar |
| `src-tauri/Cargo.toml` | 依赖 |
| `scripts/prepare-desktop-sidecar.cjs` | 准备脚本 |
| `package.json` | scripts 已存在则只文档 |
| `apps/web/src/features/settings/ConnectionForm.tsx` | 默认值对齐（谨慎） |
| `docs/**` 或 README 桌面节 | 文档 |

## 验证
```bash
pnpm desktop:check
pnpm desktop:prepare
pnpm desktop:dev   # 手动：窗口 + health
# 可选
pnpm desktop:build
```
不跑全仓 formatter；产品逻辑测沿用 web 单测即可。

## 风险
- 抢端口双 daemon 写同一 DB → 单实例检测或文档「只起一个」。
- 回滚：桌面脚本与 src-tauri 改动不影响 web 时可独立回退。

## 完成定义
- [ ] 文档可跟做打出/跑起桌面
- [ ] 能完成 health + 库列表或一次播放
- [ ] 不破坏纯 Web 路径
- [ ] sidecar prepare 在本机 triple 成功
- [ ] 未签名限制已写明
