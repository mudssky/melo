# 实施：多客户端会话

## 步骤
1. domain 会话表/结构
2. 中间件解析 client_id
3. queue/skip 分流
4. Web 生成并发送 client_id
5. 双 client 测试
6. 文档契约更新父 design
