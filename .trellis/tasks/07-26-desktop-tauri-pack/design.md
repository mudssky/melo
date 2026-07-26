# 设计：Tauri 打包

## 架构
- Web UI 资产 + Tauri shell
- daemon：sidecar 或连接已有本机实例（可配置）

## 风险
- 码签/公证平台差异 → 文档标明未签名限制
- 路径与 working directory（避免 /Volumes 启动坑若相关）
