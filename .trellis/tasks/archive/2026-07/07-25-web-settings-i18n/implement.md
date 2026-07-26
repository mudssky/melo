# WebUI 设置 i18n — 执行计划
1. settings 路由 + 组件骨架
2. ConnectionForm + 测试连接
3. i18n Context + 两份 JSON
4. LocaleSwitch + 持久化
5. ConfigReadonly
6. 测试：切 locale 文案变；切 URL 重连
## 验证
```bash
pnpm --filter web test
pnpm qa:ts
```
## 完成
- [ ] 切 base URL 可连另一 daemon
- [ ] 中/英切换生效
