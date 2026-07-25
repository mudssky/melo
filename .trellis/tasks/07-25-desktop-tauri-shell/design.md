# 桌面端 Tauri 壳 — 设计

## 方案：B（Sidecar）

```
┌─────────────── Tauri App (.app/.exe) ────────────────┐
│  ┌─────────────┐   WebView (系统)                     │
│  │  Rust 壳     │  ┌──────────────────────────────┐  │
│  │  (main.rs)   │  │  apps/web/dist (React UI)     │  │
│  │              │  │   ↓ fetch /api/*              │  │
│  │  spawn ──────┼─►│  melo daemon (sidecar)        │  │
│  │  kill        │  │  127.0.0.1:38123              │  │
│  └─────────────┘  └──────────────────────────────┘  │
└──────────────────────────────────────────────────────┘
```

## 关键决策

### sidecar 声明
```jsonc
// src-tauri/tauri.conf.json
{
  "bundle": {
    "externalBin": ["binaries/melo"]
  }
}
```
- 打包时需准备三平台二进制（或仅目标平台）：
  - `binaries/melo-x86_64-apple-darwin`
  - `binaries/melo-aarch64-apple-darwin`
  - `binaries/melo-x86_64-pc-windows-msvc.exe`
  - `binaries/melo-x86_64-unknown-linux-gnu`
- 可用构建脚本从 `cargo build --release` 拷贝 + 重命名

### 生命周期
```rust
// src-tauri/src/main.rs（草案）
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let sidecar = app.shell().sidecar("melo").expect("sidecar");
            let (mut rx, child) = sidecar.spawn().expect("spawn");
            app.manage(DaemonChild(child));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested = event {
                // kill daemon child
            }
        })
        .run(tauri::generate_context!())
        .expect("error");
}
```

### 端口冲突
- daemon 的 `port_search_limit` 已支持避让
- sidecar 启动后需把实际 base_url 传给前端（写 localStorage 或 Tauri command）
- 若端口被占，daemon 选下一个；前端通过 Tauri command 查询实际地址

### 前端访问
- Tauri v2 默认 `tauri://localhost` origin
- 前端 fetch `http://127.0.0.1:38123` 需 CORS 允许（daemon 已支持或开发期 proxy）
- 或：前端通过 Tauri `invoke` 让 Rust 壳代理请求（避免 CORS，但复杂度高，一期**不做**）

## 目录结构
```
src-tauri/
├── tauri.conf.json
├── Cargo.toml          # 依赖 tauri = "2"
├── build.rs
├── icons/
├── binaries/           # gitignore，构建时填充
│   └── melo-<target>
└── src/
    └── main.rs         # spawn/kill + 可能的 command
```

## 打包脚本（草案）
```bash
# scripts/build-desktop.sh
cargo build --release              # daemon
cp target/release/melo src-tauri/binaries/melo-$(rustc -vV | grep host | awk '{print $2}')
cd apps/web && pnpm build          # 前端
cd ../../src-tauri && cargo tauri build
```

## 与 Web 的关系
- `apps/web/dist` 是 **唯一前端产物**
- Web 部署：dist 部署到静态服务器
- Tauri：dist 嵌入 app bundle
- **前端代码零差异**

## 风险
- macOS 签名/公证（一期可 unsigned，文档说明）
- Windows SmartScreen（同上）
- 二进制体积（daemon + Rust runtime；可接受）
- 三平台 CI（一期只 mac，按需扩）

## 非目标
- 自动更新
- 系统托盘
- 移动端
