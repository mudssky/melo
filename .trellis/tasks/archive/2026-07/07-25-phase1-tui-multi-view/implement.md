# TUI 多视图浏览 — 执行计划

## 检查清单

### Task 1: 视图骨架（可并行，mock 数据）
- [ ] 新建 `src/tui/view/{mod.rs,songs.rs,search.rs,artists.rs,albums.rs,queue.rs,settings.rs}`
- [ ] 定义 `ViewKind` enum + `SelectView(N)` action
- [ ] `src/tui/app.rs` 加 `current_view` + 各视图 state 字段
- [ ] `src/tui/ui/sidebar.rs` 动态化
- [ ] `src/tui/run.rs` 按 `current_view` dispatch 渲染
- [ ] `tests/tui_multi_view.rs` 覆盖视图切换（mock state）

### Task 2: Songs 视图接入（依赖 library-surface）
- [ ] `SongsState` 持有分页数据
- [ ] 进入视图调 `GET /api/library/songs`
- [ ] 滚动到底触发下一页

### Task 3: Search 视图接入（依赖 library-surface）
- [ ] `SearchState` 输入框 + 结果
- [ ] 提交调 `GET /api/library/search`
- [ ] 结果选中可加入 queue（调 `/api/queue/add`）

### Task 4: Artists / Albums 联动（依赖 library-surface）
- [ ] 列表 + 选中显示该 artist/album 的歌曲
- [ ] 联动 Songs 视图或内嵌预览

### Task 5: Queue / Settings 接入（依赖 control-plane）
- [ ] Queue 订阅 WS，实时刷新
- [ ] Settings 调 `/api/system/config` 只读展示

### Task 6: 收尾
- [ ] `pnpm qa` 通过
- [ ] `tests/tui_multi_view.rs` 覆盖各视图状态机
- [ ] keymap 文档更新

## 验证命令

```bash
cargo test --test tui_multi_view
cargo test --test tui_app        # 回归现有 playlist 视图
pnpm qa
```

## 风险点

- 视图增多后 TUI 性能：懒加载 + 只渲染当前视图
- keymap 冲突：`1`-`8` 切视图需检查不与现有数字绑定冲突
- 后端依赖：Task 2-5 必须等对应后端 PR 合并，否则用 feature flag 隔离
