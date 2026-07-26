# Web 歌词与真封面打磨

## 状态
**planning · Wave2 · P2**

## 目标
播放条/详情接入真实 artwork URL 与歌词内容；加载失败时降级为图标或空态，布局保持稳定。

## In scope
- 使用已有 `.../artwork` 与 `.../lyrics`（及详情自带 lyrics 字段）
- `CoverArt` 真图 + onError 降级图标
- 歌词只读面板（全文；timed 行可选增强）
- 错误与空态处理

## Out of scope
- 在线歌词供应商产品化（`official-plugin-providers`）
- TUI 封面
- 强制逐字跟唱滚动为验收项
- 改播放出声语义

## 验收
- [ ] 有封面曲显示图片
- [ ] 无封面/失败不破版
- [ ] 有歌词可查看
- [ ] 测试覆盖图片失败降级与有词/无词
