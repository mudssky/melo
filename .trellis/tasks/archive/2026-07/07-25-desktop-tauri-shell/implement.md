# 桌面端 Tauri 壳 — 执行计划

## 步骤
1. `src-tauri/` 初始化（`cargo tauri init` 或手写）
2. `tauri.conf.json` 声明 sidecar + `frontendDist: ../apps/web/dist`
3. `main.rs`：spawn sidecar、存 child handle、on close kill
4. 窗口配置：暗色、最小尺寸、标题
5. 构建脚本：`scripts/build-desktop.sh`（mac 优先）
6. `binaries/` 加 .gitignore
7. 手动验证：起 app → daemon running → 前端可用 → 退出清理
8. 文档：README 桌面端章节

## 验证
```bash
# 准备二进制
cargo build --release
cp target/release/melo src-tauri/binaries/melo-$(rustc -vV | awk '{print $2"'}")

# 构建前端
pnpm --filter apps/web build

# Tauri dev
cd src-tauri && cargo tauri dev

# 打包
cargo tauri build
```

## 完成标准
- [ ] `cargo tauri dev` 能起完整 app
- [ ] macOS `.app` 可分发（unsigned 可接受）
- [ ] daemon 生命周期正确
- [ ] 前端功能与 Web 版一致

## 备注
- Windows/Linux 打包可后置，但 design 要预留
- 签名/公证单开任务（若需商店分发）
