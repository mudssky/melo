# Web 播放状态机硬化与回归

## 状态
**in_progress · Wave0 · P0**

## 目标
把「基本能听」焊成「点 20 次不怪跳」：明确 local/remote 状态机、断线重连、进度/切歌/循环边界，并留下自动化回归。

## 背景
验收期暴露过：出声模式误触清进度、双模式进度源不一致、手势 play 与 snapshot 回跳竞态。`playNow` / `skip-*` / 三态循环已落地，缺系统化契约测试。

## In scope
- 文档化状态机（事件：点播、上下首、pause/play、seek、mode cycle、WS 快照、重连）
- 修复仍存在的回跳/双播/进度清零类 bug
- Vitest：playNow、skip+stream、mode cycle、重连保护窗
- 可选：少量组件测 PlayerBar 模式按钮与错误条

## Out of scope
- 新播放功能（历史、歌词页）
- 改 session 存储 schema
- Tauri

## 验收
- [x] design 状态机表与父契约出声表一致
- [x] 回归用例覆盖点播/上下首/循环/重连至少各 1
- [x] `pnpm --filter @melo/web test` + typecheck 绿
- [ ] 手工：连续点歌与切模式不出现双声或进度无故归零
