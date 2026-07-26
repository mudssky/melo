# 官方插件/歌词源产品化

## 状态
**planning · Wave3 · P3**

## 目标
在现有 provider/Wasm 边界上交付 **1 个（优先 lrclib）可开关、有文档的官方能力**，默认关闭外网。

## In scope
- 盘点 `src/domain/library/lyrics/**` 与配置项
- lrclib 默认可配通：超时、错误、SSRF 守卫
- 配置示例 + 安全说明
- 失败降级本地/空词

## Out of scope
- 第三方插件市场
- 任意动态库 ABI
- 默认开启 online

## 验收
- [ ] 文档可跟做开启
- [ ] 开启后能拉到词（网络允许）或明确错误
- [ ] 默认关闭不影响离线听歌与本地词
