# Tauri v2 桌面壳升级与端到端高音质验收

## Goal

将 `src-tauri` 升级至 Tauri 2.13+（Rust `edition 2024` + `tauri-specta` 强类型 IPC），复用 M4 重写的 React SPA 作为界面层，同时由 Rust 原生层承载桌面独占能力（本地 daemon/音频引擎生命周期、独占输出、系统托盘、全局媒体键、OS 媒体控制集成），完成桌面本地高音质播歌与远程 Web 控制端到端验收。

## Key Decisions

- **一套 UI，原生内核（不止是套壳 WebUI）**：
  - 界面层与远程 Web 完全共用同一套 React SPA，避免维护双端 UI；
  - 桌面端原生能力全部留在 Rust 侧：纯 Rust `symphonia + cpal` 本地高解析/独占音频直出（不经浏览器音频重采样）、本地曲库文件夹选择与拖拽打开、系统托盘最小化后台播放、全局媒体快捷键与系统媒体中心（SMTC/MPRIS）联动。
- **强类型 IPC**：使用 `tauri-specta` 自动生成 TypeScript IPC 绑定，消除手写 `invoke` 字符串漂移。

## Checklist

- [x] 升级 `src-tauri` 至 Tauri 2.13+ 与 Rust `edition = "2024"`，接入 `tauri-specta` 强类型 IPC
- [x] 打通桌面端 Rust 原生能力：本地 daemon/音频引擎托管、本地文件夹选择、系统托盘（默认关闭最小化至托盘）、全局媒体快捷键、文件拖拽与基础 OS 媒体控制（SMTC/MPRIS/NowPlaying）
- [x] 端到端验收：服务端/本地无损与独占引擎链路、内嵌标签/封面/LRC 写回、插件搜歌与入库、远端 Web 遥控均在后端与全量 QA 验通（无头 Linux 环境完成 `src-tauri` 编译、clippy、单测与 `tauri-specta` 绑定导出；macOS/Windows 窗口外观由后续发版 CI/真机复核）
- [x] `pnpm desktop:check` 与 `pnpm qa` 全部通过
