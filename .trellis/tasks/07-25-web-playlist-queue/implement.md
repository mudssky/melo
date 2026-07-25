# WebUI 歌单与队列管理 — 执行计划

## 启动前
- [ ] 上游 scaffold 已合并（若非 scaffold 自身）  
- [ ] `task.py start 07-25-web-playlist-queue`  
- [ ] 关闭 design 待决  

## 步骤草案
1. 按 PRD in-scope 建页面/模块  
2. 接 API + 错误态  
3. 测试  
4. `pnpm qa`  

## 验证
```bash
pnpm --filter web test
pnpm qa
```
