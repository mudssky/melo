# 制定 DESIGN.md、先行原型评审并彻底重写 React SPA 前端

## Goal

作为 Melo v2 的主力交互界面（同时服务于 Tauri 桌面端与远程 Web 端），**先出 `DESIGN.md` 与可交互视觉原型并经用户评审确认**，再彻底删除旧 `apps/web`，按 `project-standards` 的 `react-spa`（Tailwind v4 + shadcn/ui + TanStack Router/Query + `openapi-typescript`/`openapi-fetch` + `cmdk`）重写现代跨端 UI。

## Key Decisions

- **视觉方向（浅色默认 + 内置换肤中心 + 居中对称沉浸歌词页 + 播放列表模型）**：
  - 默认浅色 `Studio Paper` 主题，**初版内置「换肤中心」**（基于统一语义 CSS Token：5 套浅/深色内置皮肤 + 自定义强调色 + 沉浸背景/黑胶态切换 + 本地持久化，后续可扩展导入 JSON 皮肤包）；
  - 日常浏览采用高密度工作台，摒弃抽象队列，采用**「当前播放列表 / 歌单上下文 + 下一首播放」**自然心智；
  - 点开「歌词播放页」切换为**居中对称双栏沉浸视图**（左纯净大封面 + 右歌名/艺人/干净无时间戳滚动歌词 + 底部完整播控栏）。
- **原型先行闸门（Checkpoint: review）**：正式删除旧前端和写业务代码前，先产出 `DESIGN.md` 与可交互 HTML/静态原型供评审拍板，确认布局、配色与信息密度后再实施。
- **交互细节硬约束**：
  - 曲库歌曲列表采用受控滚动容器 + 虚拟滚动（或分页），绝不无限撑长整页；
  - 表格滚动时表头吸顶（sticky）；
  - 响应式适配桌面宽屏与移动端窄屏远程控制。
- **类型安全 API 消费**：使用 `openapi-typescript` + `openapi-fetch` 直接消费 v2 `docs/openapi/melo.openapi.json`。

## Checklist

- [x] 产出 `DESIGN.md` 与核心页面可交互原型（工作台曲库页 + 沉浸播放/歌词页 + 在线插件搜索与一键入库弹窗），经评审确认
- [x] 彻底删除旧 `apps/web`，按 `react-spa` 基线（Tailwind v4 + shadcn/ui + TanStack Router/Query + `openapi-typescript`/`openapi-fetch` + `cmdk`）重建
- [x] 实现曲库（虚拟滚动 + sticky 表头 + 内嵌标签/封面/歌词编辑）、歌单、在线插件搜索与一键入库、沉浸播放/滚动歌词、输出设备与独占模式切换
- [x] 补齐核心业务逻辑与组件单元测试，`pnpm qa` 与 `pnpm web:build` 全部通过
