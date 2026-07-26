# 对外插件系统（Wasm） — 设计

## 目标
Wasm 沙箱插件挂接 hooks：metadata / smart / organize / import。

## 边界
- 清单 `plugin.toml`：name、entry wasm、hooks、权限
- host ABI：用 wasmtime；限制 WASI（仅必要能力）
- 生命周期：daemon 启动加载；崩溃隔离

## hooks
- `metadata(path) -> metadata`
- `smart_query(query) -> song_ids`
- `organize_match(metadata) -> target_path`
- `import_hook(song_ids)`

## 示例插件
- `melo-plugin-timestamp-template`：演示 organize hook

## 安全
- 资源限额（fuel/内存）
- 默认禁网
- 签名验证（可选二期）

## 非目标
- 原生 .so/.dll ABI
