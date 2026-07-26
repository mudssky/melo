# 设计：批量库操作

## UI
- TrackRow 增加选择态；工具条：加入队列 / 加入歌单
- 选择集存在页面级 store 或组件 state，路由切换可清空

## API
- 复用现有 add 批量 body（若仅单 id 则循环或扩展 API 一次多 id——**优先扩展一次多 id 减少往返**）
- 失败：返回每 id 错误或 first error + 已成功数

## 无障碍
工具条按钮 min 44px；aria 选中计数。
