# WebUI 媒体库浏览与搜索

## 状态
**planning / post-MVP** — WebUI 切片。技术栈：React + Vite + TS。

## 父级
`07-25-web-frontend` ← `07-25-melo-post-mvp-roadmap`

## 目标
Songs/Artists/Albums/Search 页面，对接 library API。

## 依赖
硬依赖 web-scaffold

## In scope
- 列表 + 分页/无限滚动
- 曲目详情（元数据、歌词只读）
- 搜索框对接 smart query
- 空态/加载/错误态
- 「加入队列」动作（调 queue API）

## Out of scope
- 封面大图优化（可后接 blob）
- organize UI

## 验收
- [ ] 扫库后 Web 可见歌曲列表
- [ ] 搜索返回与 CLI 一致语义
- [ ] 组件/集成测试覆盖关键列表渲染

## 备注
- 不实现浏览器本地解码播放  
- 更新：2026-07-25
