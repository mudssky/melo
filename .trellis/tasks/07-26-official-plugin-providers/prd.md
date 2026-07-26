# 官方插件/歌词源产品化

## 状态
**planning · Wave3 · P3**

## 目标
在现有 provider/Wasm 边界上，交付 **1–2 个官方可用能力**（优先歌词源），带配置、文档与开关，而不是只留接口。

## In scope
- 盘点 `src/domain/plugin/**` 与 `library/lyrics/providers`
- 官方 lrclib（或已有）默认可配通
- 配置示例 + 安全：默认关闭外网
- 失败降级本地词

## Out of scope
- 第三方插件市场
- 任意 ABI 动态库

## 验收
- [ ] 文档可跟做开启
- [ ] 开启后能拉到词（网络允许时）或明确错误
- [ ] 默认关闭不影响离线
