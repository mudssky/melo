# 实施：Tauri 桌面壳打包

## 步骤
1. [x] `desktop:check` 修复：缺 triple 时 `--ensure` + prepare；`pnpm desktop:check` 绿
2. [x] `lib.rs`：38123 占用则复用；owns_sidecar 控制退出 kill
3. [x] Web `getBaseUrl`：Tauri 运行时默认 `http://127.0.0.1:38123`
4. [x] `devUrl` 对齐 Vite **5174**；README 开发/打包/未签名/与纯 Web 并行
5. [x] prepare 脚本 `--ensure` / chmod
6. [ ] 可选：本机 `desktop:dev` 窗口冒烟（环境允许时）

## 验证
```bash
pnpm desktop:prepare   # 本机已通过
pnpm desktop:check     # ensure ok + cargo check 通过
pnpm --filter @melo/web exec vitest run src/api/client.auth.test.ts  # 含 Tauri baseURL
```

## 完成定义
- [x] 文档可跟做
- [x] check/prepare 在本机 triple 成功
- [x] 不破坏纯 Web 路径
- [x] 未签名限制已写明
- [x] 端口复用避免双 daemon
