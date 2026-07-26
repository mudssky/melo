# 设计：官方能力产品化

## 策略
先 **内置 provider 产品化**，Wasm 插件作可选加载；避免一上来市场。

## 配置
复用 `library.lyrics.providers.*`；文档写清 timeout 与隐私。

## 安全
- 默认 enabled=false
- SSRF：仅允许配置的 base_url host
