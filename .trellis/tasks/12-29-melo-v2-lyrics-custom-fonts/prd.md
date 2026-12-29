# 歌词专用字体切换与自定义字体支持（方案已确认）

## Goal

为沉浸播放页歌词与悬浮歌词提供独立的字体切换能力，在不膨胀应用安装包体积的前提下，支持本机系统字体、上传个人字体跨端同步，以及按需下载精选开源字体，显著提升不同曲风（古风 / 民谣 / ACG / 爵士等）的听音仪式感。

---

## 已确认设计决策（2026-12-29 定稿）

1. **零安装包体积膨胀策略（3 条字体来源）**：
   - **本机系统字体**：桌面端（Tauri 原生枚举）与浏览器（Local Font Access API / 手填字体族名）直接选用已安装字体，零下载开销；
   - **自定义字体上传（复用本地 `BlobStore`）**：支持用户上传个人 `.woff2` / `.ttf` / `.otf` 字体文件存入服务端 `BlobStore`（`kind = "custom_font"`），后端通过带 `Cache-Control: immutable` 与 `ETag` 的接口分发，一台设备上传、Web 与桌面多端通用（桌面离线缓存可顺带缓存该字体）；
   - **精选免费商用开源字体按需下载（可选快捷项）**：安装包不内嵌大体积中文字体，可在设置/换肤抽屉提供 2~3 款 OFL/Apache 2.0 字体（如霞鹜文楷 LXGW WenKai、思源宋体）的「按需一键拉取并存入 BlobStore」入口。
2. **独立作用域与同步**：
   - 仅作用于沉浸播放页歌词（`ImmersivePlayer`）与悬浮歌词（`FloatingLyricsSurface`），绝不改变曲库工作台与表格排版；
   - 字体族、字重与自定义字体选择随服务端视图/皮肤偏好持久化，跨端保持一致，并开放于 `PlayerSkinDrawer`。

---

## Checklist（排期到 v2.4 后获批实施，前置依赖 `12-29-melo-v2-media-storage-blob-strategy`）

- [x] 确认零体积膨胀字体来源策略（系统字体 + 上传入 `BlobStore` + 可选按需下载开源字体）与作用域边界
- [ ] 基于 `BlobStore` 新增自定义字体上传、列表、删除与不可变缓存读取 API（校验字体格式与大小上限）
- [ ] 在 `playerSkinStore` 与服务端偏好中增加 `lyricsFontFamily` / `lyricsFontBlobId` / 字重调节
- [ ] 接入 `ImmersivePlayer` 与 `FloatingLyricsSurface`（动态 `@font-face` 加载与回退），补齐桌面端系统字体枚举
- [ ] 补齐测试并通过 `pnpm qa`
