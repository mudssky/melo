# 自动更新机制（Tauri Updater + CLI 自更新）与发版 CI/CD 流水线

## Goal

在 MVP 正式发版前打通双端自动更新（Tauri v2 tauri-plugin-updater 签名更新 + CLI melo update 自更新与 SHA256 校验）以及多平台发版 CI/CD 流水线（PR 质量门禁 + Tag 自动构建 Windows/macOS/Linux 安装包与 latest.json 更新清单）。
