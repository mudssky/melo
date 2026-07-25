# 后MVP 路线图 — 执行计划（父级）

## 检查清单

### 规划完成
- [x] 创建父任务与 12 子任务  
- [x] 父 PRD/design 写清分期与非目标  
- [x] 子任务 PRD 占位  

### 启动某子任务前（每次）
- [ ] `task.py start <child>`  
- [ ] 补全该 child 的 design.md + implement.md  
- [ ] 确认与 MVP API 的兼容策略  
- [ ] 用户确认进入实现（post-MVP 默认不自动开工）  

### 本父任务关闭条件
- [ ] 全部子任务完成或明确取消/延期并记录  
- [ ] `task.py archive` 本父任务  

## 验证

```bash
python3 ./.trellis/scripts/task.py list
# 应看到 07-25-melo-post-mvp-roadmap 下 12 children，均为 planning 直至主动 start
```
