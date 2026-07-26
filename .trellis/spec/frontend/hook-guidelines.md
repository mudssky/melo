# Hook / 组合逻辑规范

> **Web** 使用 React hooks 与 TanStack Query。  
> **TUI** 使用 Rust 模块化组合（无 React hooks）——与 Web **同级**，不是附录翻译。

---

## Web：React hooks

| 类别 | 位置 / 示例 | 职责 |
|------|-------------|------|
| 播放同步 | `features/player/usePlaybackSync.ts` | WS/轮询 → `playbackStore.applySnapshot` |
| 本地出声 | `features/player/useLocalAudio.ts`、`localAudio.ts` | browser `HTMLAudioElement` |
| 健康检查 | `api/useHealth.ts` | daemon 可达性 |
| 服务端数据 | React Query（`main.tsx` 的 `QueryClient`） | 曲库/歌单缓存与失效 |
| 域内组合 | feature 内 `use*` | 只服务本域 UI |

命名：鼓励 `useX` 前缀。

### 模式

1. **数据获取** — Query + 稳定 queryKey；默认 `refetchOnWindowFocus: false`。
2. **传输** — envelope 在 `api/client.ts`；hooks 调 `api/*`，不复制 fetch 样板。
3. **播放** — 权威快照只经 `applySnapshot`；`usePlaybackSync` 管通道标记。
4. **副作用** — WS/定时器/Audio 在 `useEffect` 成对清理；不在 render 相位写 localStorage。
5. **测试** — mock fetch；纯函数与 hook 解耦。

### 反模式（Web）

- 组件内裸 `fetch` 复制 envelope
- 绕过 `api/ws.ts` 私建 WebSocket
- 缓存全曲库永不失效

### 锚点（Web）

- `usePlaybackSync.ts`、`useLocalAudio.ts`、`api/useHealth.ts`、`main.tsx`

---

## TUI：组合模块（一等终端逻辑）

TUI **没有** React hooks；对等物是小模块 + `App` 方法，保持可测、可复用。

| 关注点 | 模块 / 位置 | 说明 |
|--------|-------------|------|
| 拉数 / 订阅 | `client.rs`、`ws_client.rs`、`run.rs` | bootstrap、WS、周期 home 刷新 |
| 状态 | `app.rs` | 视图、焦点、viewport、pending |
| 进度外推 | `playback_clock.rs` | 减少为进度疯狂重绘 |
| 输入 | `keymap.rs`、`mouse.rs`、`event.rs` | 序列与 Action |
| 领域辅助 | `lyrics.rs`、`cover.rs`、`theme.rs` | 歌词/封面/主题 |
| 列表窗口 | `viewports.rs` | 选中跟随 |

### 模式

1. **副作用集中在 run/client** — 不在 `ui/` 订阅网络。
2. **App::apply_*** — snapshot 合并的唯一入口，避免面板各自 parse。
3. **可配置 keymap** — 用户键位走 settings，不写死魔法键散落各处。
4. **与 CLI 共享客户端** — 经 `ApiClient` 的命令与错误语义稳定，利于 CLI 单独打包。

### 反模式（TUI）

- 为对齐 Web 引入 hooks 运行时或 React
- 在绘制路径分配重资源或同步扫盘
- 复制一份与 `App` 脱节的隐藏状态

### 锚点（TUI）

- `src/tui/client.rs`、`src/tui/run.rs`、`src/tui/app.rs`
- `src/tui/keymap.rs`、`src/tui/playback_clock.rs`
