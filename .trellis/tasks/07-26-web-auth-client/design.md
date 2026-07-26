# 设计：Web 鉴权客户端

## 存储
`localStorage['melo.apiToken']`（名称 design 固定）；不跟 baseUrl 以外的密钥混存。

## 注入
- fetch 封装统一头
- WS URL 或协议按 daemon 最终方案

## UX
设置页「连接」区增加 Token；保存后 invalidate queries。
