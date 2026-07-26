# Web 歌词与真封面打磨

## 状态
**planning · Wave2 · P2**

## 目标
播放条/详情使用真实 artwork URL 与歌词内容；失败可降级，不再长期「永远占位」。

## In scope
- `GET .../artwork` 与 lyrics API 接入 UI
- CoverArt 真图 + 失败占位
- 歌词只读面板（跟不跟滚动可做最小：静态全文或简易滚动）
- 缓存头/错误处理

## Out of scope
- 在线抓取供应商产品化（见 Wave3）
- TUI 封面（已有独立历史任务）

## 验收
- [ ] 有封面曲显示图片
- [ ] 无封面不破版
- [ ] 有歌词可打开查看
- [ ] 测试 mock 图/词
