# 服务器出声控制权互斥

## 状态
**planning · MVP-Remote+ · P1**

## 目标
remote/服务器扬声器同时仅一个 controller，避免多端抢 pause/next。

## In scope
- 获取/释放/接管控制权 API
- 租约心跳
- 无控制权操作返回明确错误
- Web remote 模式 UI 提示占用者

## Out of scope
- 多房间多后端输出

## 验收
- [ ] 一端持锁时另一端 play 失败或只读
- [ ] 接管流程可测
- [ ] 持锁端断开后租约过期可抢
