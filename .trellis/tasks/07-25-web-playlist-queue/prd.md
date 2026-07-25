# WebUI 歌单与队列管理

## 状态
**planning / post-MVP** — WebUI 切片。技术栈：React + Vite + TS。

## 父级
`07-25-web-frontend` ← `07-25-melo-post-mvp-roadmap`

## 目标
playlist CRUD/load 与 queue 可视化操作。

## 依赖
硬依赖 scaffold；软依赖 library（加歌）

## In scope
- 歌单列表/详情/创建/重命名/删除
- add/remove songs
- load to queue（replace/append）
- queue 列表：reorder/remove/clear/play index

## Out of scope
- smart playlist 可视化编辑器（可后置）

## 验收
- [ ] Web 完成 load 歌单后 queue 与 API 一致
- [ ] 危险删除有确认

## 备注
- 不实现浏览器本地解码播放  
- 更新：2026-07-25
