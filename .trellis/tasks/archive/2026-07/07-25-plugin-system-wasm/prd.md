# 对外插件系统（Wasm 边界）

## 状态
**planning / post-MVP · P3**

## 目标
Wasm 沙箱插件挂接 metadata / smart / organize / import hooks。

## In scope
- 清单、生命周期、host ABI
- 示例插件
- 崩溃隔离

## Out of scope
- 原生 `.so` ABI 插件

## 验收
- [ ] 示例插件改变可观测行为
- [ ] 插件 panic 不拖垮 daemon
