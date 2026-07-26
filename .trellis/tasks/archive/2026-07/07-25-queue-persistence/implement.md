# Queue 持久化 — 执行计划
1. migration: player_session 表
2. repository: get/save session
3. PlayerService 钩子：变更防抖 + 关停 flush
4. 启动加载 + 校验
5. 配置项 + doctor
6. 测试：kill -9 后恢复、损坏清理、关闭开关
## 验证
```bash
cargo test --test player_session_recovery
cargo test --test player_service
pnpm qa
```
## 完成
- [ ] 重启 queue 顺序/index 恢复
- [ ] 损坏可清理
- [ ] 开关可用
