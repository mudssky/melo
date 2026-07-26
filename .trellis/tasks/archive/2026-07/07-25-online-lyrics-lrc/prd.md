# 在线歌词抓取与 LRC 结构化入库

## 状态
**planning / post-MVP · P2**

## 目标
本地无歌词时可配置 provider 抓取；LRC 解析为时间轴供 TUI/Web 高亮。

## In scope
- provider 接口 + 至少 1 个可关断实现
- LRC 解析与存储 schema
- API 暴露时间轴
- 用户隐私：默认不联网

## Out of scope
- 强制联网
- 付费源默认集成

## 验收
- [ ] 解析测试覆盖偏移/双语
- [ ] 可关闭 provider
