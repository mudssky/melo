# 制定 DESIGN.md、先行原型评审并彻底重写 React SPA 前端

## Goal

作为 Melo v2 的主力交互界面（同时服务于 Tauri 桌面端与远程 Web 端），**先出 `DESIGN.md` 与可交互视觉原型并经用户评审确认**，再彻底删除旧 `apps/web`，按 `project-standards` 的 `react-spa`（Tailwind v4 + shadcn/ui + TanStack Router/Query + `openapi-typescript`/`openapi-fetch` + `cmdk`）重写现代跨端 UI。

## Key Decisions

- **视觉方向（方案 C：克制高密度工作台 + 沉浸播放/歌词页）**：
  - 日常浏览曲库、歌单、搜歌与插件入库采用克制高密度工作台风格：清晰展示音频规格徽标（如 `FLAC 24-bit/96kHz · Exclusive`）、支持 `cmdk` 全局命令面板；
  - 点开「正在播放 / 全屏歌词」时切换为沉浸唱片氛围视图（封面动态取色、柔和景深、居中大字时间轴滚动歌词与可选电平动效）。
- **原型先行闸门（Checkpoint: review）**：正式删除旧前端和写业务代码前，先产出 `DESIGN.md` 与可交互 HTML/静态原型供评审拍板，确认布局、配色与信息密度后再实施。
- **交互细节硬约束**：
  - 曲库歌曲列表采用受控滚动容器 + 虚拟滚动（或分页），绝不无限撑长整页；
  - 表格滚动时表头吸顶（sticky）；
  - 响应式适配桌面宽屏与移动端窄屏远程控制。
- **类型安全 API 消费**：使用 `openapi-typescript` + `openapi-fetch` 直接消费 v2 `docs/openapi/melo.openapi.json`。

## Checklist

- [ ] 产出 `DESIGN.md` 与核心页面可交互原型（工作台曲库页 + 沉浸播放/歌词页 + 在线插件搜索与一键入库弹窗），经评审确认
- [ ] 彻底删除旧 `apps/web`，按 `react-spa` 基线（Tailwind v4 + shadcn/ui + TanStack Router/Query + `openapi-typescript`/`openapi-fetch` + `cmdk`）重建
- [ ] 实现曲库（虚拟滚动 + sticky 表头 + 内嵌标签/封面/歌词编辑）、歌单、在线插件搜索与一键入库、沉浸播放/滚动歌词、输出设备与独占模式切换
- [ ] 补齐核心业务逻辑与组件单元测试，`pnpm qa` 与 `pnpm web:build` 全部通过
