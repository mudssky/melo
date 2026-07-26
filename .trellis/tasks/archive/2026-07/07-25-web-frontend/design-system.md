# Melo WebUI 设计系统（APlayer 取向）

> 状态：planning 设计基线  
> 栈：React + Vite + TypeScript  
> 参考：DIYgod/APlayer 的信息架构与播放器交互（**精神仿写，不嵌入 aplayer 运行时**）  
> 工具：ui-ux-pro-max design-system + UX 清单

## 1. 产品定位

| 维度 | 选择 |
|---|---|
| 产品类型 | 本地音乐库管理 + 遥控播放（Entertainment / Tool 混合） |
| 默认播放模式 | **Remote control**：声音出在 daemon 宿主（mpv） |
| 后置模式 | Browser local decode（独立任务，UI 预留模式切换位） |
| 视觉锚点 | **APlayer 式播放器壳** + 暗色内容区（库/歌单长列表） |

## 2. APlayer 要对齐的（Do）

从 APlayer 继承的是 **布局语言与交互节奏**，不是像素级复刻：

1. **固定播放器壳**（底部或贴底卡片）：封面 | 曲目信息 | 进度 | 控件，一眼可操作  
2. **封面方图** 在左侧；播放中可有极轻旋转/呼吸（`prefers-reduced-motion` 时关闭）  
3. **进度条可拖拽**；缓冲/加载有独立可视层（不阻塞主线程）  
4. **主按钮 = Play/Pause**，尺寸 ≥44×44；prev/next 次之  
5. **可展开列表**（APlayer playlist）：当前队列一键展开/收起，当前曲高亮  
6. **模式循环**：顺序 / 列表循环 / 单曲 / 随机（映射 daemon repeat+shuffle）  
7. **音量** 纵向或横向滑杆；**静音切换**；不碰 OS 全局静音策略  
8. **迷你模式（mini）**：仅保留封面+播放+进度细条，适合叠在库页底部  
9. **歌词区（可选）**：时间轴滚动；无歌词时空态文案，不占死布局  

## 3. 明确不要的（Don't）

- 不要把 emoji 当图标（用 **Lucide**）  
- 不要整页只有播放器、没有库管理（Melo 不是博客挂件）  
- 不要 hover-only 才能用的控件（触屏可点）  
- 不要去掉 focus ring  
- 不要在 WebUI 一期做浏览器解码（避免和 APlayer「本地 audio 元素」混淆）  
- 不要 clutter：主屏单一主 CTA（播放）  

## 4. 整体布局（桌面 ≥1024）

```
┌─────────────────────────────────────────────────────────────┐
│ TopBar: Logo · 搜索 · 连接状态 · 设置                         │
├──────────┬──────────────────────────────────────────────────┤
│ Sidebar  │  Main（路由内容）                                  │
│ Library  │  - Songs / Artists / Albums / Search               │
│ Playlists│  - Playlist detail                                 │
│ Queue*   │  - virtualized list                                │
│ Settings │                                                    │
├──────────┴──────────────────────────────────────────────────┤
│ APlayer-like PlayerBar（始终可见，z-index 最高层之一）         │
│ [Cover] Title / Artist     ─────●────────  3:21 / 4:05       │
│         ♡  ⇄  ⏮  ⏯  ⏭  🔊  ☰(list)  ···                     │
└─────────────────────────────────────────────────────────────┘
         ▲ 展开时向上弹出 Queue/Playlist panel（sheet）
```

\* Queue 也可只在 PlayerBar 的 list 面板中出现，侧栏可不重复。

### 移动（≤768）

- 底栏 **Tab ≤4**：库 / 歌单 / 搜索 / 设置  
- **PlayerBar 贴底**（在 tab 之上或合并 mini bar）  
- 列表全宽；无横滑  
- 安全区：`env(safe-area-inset-bottom)`  

## 5. 视觉 Token

### 5.1 色彩（暗色 OLED + APlayer 粉强调）

融合 ui-ux-pro-max「Music Streaming Dark」与 APlayer 经典粉强调：

| Token | Hex | 用途 |
|---|---|---|
| `--bg` | `#0F0F23` | 页面背景 |
| `--surface` | `#1B1B30` | 卡片/侧栏/播放器壳 |
| `--surface-2` | `#27273B` | 悬停行、输入底 |
| `--fg` | `#F8FAFC` | 主文字 |
| `--fg-muted` | `#94A3B8` | 次要文字 |
| `--border` | `#312E81` / `rgba(255,255,255,0.08)` | 分割线 |
| `--accent` | `#EA4C89` | **APlayer 粉**：播放主按钮、进度已播放、当前曲指示 |
| `--accent-2` | `#22C55E` | 成功/在线指示（连接 daemon） |
| `--danger` | `#EF4444` | 删除确认 |
| `--focus` | `#EA4C89` | focus ring 2–4px |

对比：正文 ≥4.5:1；进度条轨道用 `--surface-2`，已播放用 `--accent`。

**浅色模式（可选二期）**：表面 `#FFFFFF`，文字 `#0F172A`，accent 仍 `#EA4C89`（对齐经典 APlayer 白天主题）。一期默认 **仅暗色**。

### 5.2 字体

APlayer 偏系统无衬线；长会话库管理需要可读性：

- **UI / 标题**：`Inter` 或 `Poppins`（500/600）  
- **正文 / 列表**：`Inter` / `Poppins` 400  
- **时间码**：`tabular-nums`（等宽数字防跳动）  
- 基础 16px；行高 1.5；列表标题可截断 + title tooltip  

> 不用 Righteous 等展示体，避免「音乐节海报」感，偏离 APlayer 清爽。

### 5.3 圆角与阴影

- 播放器壳：`border-radius: 4px–8px`（APlayer 偏小圆角）  
- 封面：`4px`  
- 列表行：直角或 `4px` hover  
- 阴影：轻 elevation（`0 2px 8px rgba(0,0,0,.35)`），暗色少光污染  
- 间距：**8px 网格**  

### 5.4 动效

- 微交互 **150–300ms**，ease-out 进入  
- 进度拖拽实时跟手；松手再 commit seek  
- 列表切换 crossfade 或 0 动画（性能优先）  
- `prefers-reduced-motion: reduce`：关闭封面旋转、减弱过渡  

## 6. 组件清单（映射任务）

| 组件 | APlayer 对应 | 任务 |
|---|---|---|
| `PlayerBar` | 主播放器条 | web-player-shell |
| `PlayerMini` | mini 模式 | web-player-shell |
| `CoverArt` | pic | player + library |
| `SeekBar` | 进度 | web-player-shell |
| `VolumeControl` | 音量 | web-player-shell |
| `PlayModeToggle` | order | web-player-shell |
| `QueueSheet` | list 展开 | web-player-shell / playlist-queue |
| `TrackRow` | list item | library / queue |
| `SearchField` | — | library / topbar |
| `SidebarNav` / `BottomTabs` | — | scaffold |
| `ConnectionBadge` | — | settings |
| `EmptyState` | — | 各 feature |

图标：Lucide（`Play`, `Pause`, `SkipBack`, `SkipForward`, `Volume2`, `ListMusic`, `Repeat`, `Shuffle`, `Heart` 可选）。

## 7. 关键状态

| 状态 | 表现 |
|---|---|
| Loading >300ms | 列表 skeleton（脉冲），非整页白屏 |
| 空库 | 插画/简图标 +「去扫描」说明（链到文档/CLI） |
| 断连 daemon | TopBar 红/灰徽章 + 重试；PlayerBar disabled |
| 播放错误 | 行内 error + toast（aria-live polite） |
| 破坏性删除 | 确认对话框；危险按钮分离 |
| 异步按钮 | disabled + spinner，防双击 |

## 8. 无障碍（硬性）

- 所有控件原生 `<button>` / `<input type="range">`  
- Play 按钮 `aria-label` 随状态变（播放/暂停）  
- 进度条 `aria-valuemin/max/now` + 键盘左右调节  
- 焦点顺序：侧栏 → 主区 → 播放器  
- 颜色不只表达状态（当前曲：左边 accent 竖条 + 字重）  
- 触控目标 ≥44×44  

## 9. 响应式断点

| 断点 | 布局 |
|---|---|
| &lt;768 | Bottom tabs + full PlayerBar |
| 768–1023 | 可折叠侧栏 |
| ≥1024 | 固定侧栏 + 主区 + PlayerBar |

## 10. 与后端语义映射

| UI | API |
|---|---|
| Play/Pause | `/api/player/play` `/pause` `/toggle` |
| Seek | `/api/player/seek` |
| Next/Prev | `/next` `/prev` |
| Volume/Mute | player volume/mute API |
| Queue list | `/api/queue` |
| Load playlist | playlist load |
| Live progress | `/api/ws/*` playback |

**Remote 模式**：UI 不创建 `HTMLAudioElement`。  
**Local 模式（后置）**：才挂 audio 元素，可复用同一 PlayerBar 皮肤。

## 11. 信息架构路由

```
/                     → redirect /library/songs
/library/songs
/library/artists
/library/albums
/library/search?q=
/playlists
/playlists/:id
/settings
```

深链接可分享；返回保留滚动位置（state preservation）。

## 12. 反模式检查（交付前）

- [ ] 无 emoji 图标  
- [ ] 可点击元素有 cursor-pointer 与 pressed 反馈  
- [ ] 列表 50+ 虚拟滚动  
- [ ] 无布局抖动（封面固定 aspect-ratio）  
- [ ] 暗色对比达标  
- [ ] reduced-motion 验证  

## 13. 设计参考链接

- APlayer 文档：https://aplayer.js.org  
- APlayer 仓库：https://github.com/DIYgod/APlayer  
- 本设计 **不** vendor 其 JS；仅 UX 模式参考  

## 14. 落地位置

- 本文件：`.trellis/tasks/07-25-web-frontend/design-system.md`  
- 总设计：`design.md`（架构 + 本系统引用）  
- 子任务 design 引用本文件对应组件节  

---

*变更需同步更新 web-frontend/prd 验收中的「视觉与 APlayer 一致性」条目。*
