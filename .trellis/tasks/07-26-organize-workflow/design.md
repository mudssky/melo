# 设计：Organize 日常工作流

## 1. 目标与决策
将 organize 从「能 preview 统计」推进为日常 **preview → 确认 → apply** 闭环；**CLI 为主**，Web 可只读预览或简单触发。  
后端已有：
- `POST /api/library/organize/preview` → `LibraryOrganizePreviewResponse`
- `POST /api/library/organize/apply` → `LibraryOrganizeApplyResponse`
- domain：`LibraryService::preview_organize` / `apply_organize`（规则 + 可选 Wasm `organize_match`）

## 2. 流程
```
1. preview(song_id?) → 行列表：song_id, source, target, rule_name, 冲突标记
2. 用户阅读统计（将移动数 / 冲突数 / 跳过数）
3. 显式确认后 apply 同 scope
4. apply 后 publish LibraryEvent（若路径变更影响列表）→ Web refresh 可吃到
```

## 3. CLI / API 契约
- CLI：`melo library organize preview|apply`（审计 `src/cli/library/run.rs` 现名；若仅 HTTP 则文档用 curl）。
- **默认 dry-run = preview**；apply 必须二次确认或 `--yes`。
- 失败：文件级原因进入响应/stderr（存在则展示；缺失则补 `failed: [{song_id, error}]` 小扩展，须 OpenAPI）。
- 路径穿越、逃出 library root：domain 已拒则 API 映射 4xx；文档写清。

## 4. 安全
- 默认不删源；移动/重命名按规则；sidecar 歌词跟随（`sidecar_targets` 已有）。
- 不静默 `--force` 覆盖冲突；冲突策略写进 help。
- 不在 Web 提供无确认一键 apply 到生产库（若做按钮必 modal）。

## 5. Web（可选最小）
- Settings 或 Library 工具：「预览整理」只读表；Apply 可二期或仅 CLI。
- 本任务验收以 CLI/HTTP + 文档为主；Web 非必须但若半成品按钮则做完或隐藏。

## 6. 边界
- 无自动定时整理、无复杂 GUI 规则编辑器。
- 不重做 beets 全兼容。
- 不改播放队列语义。

## 7. 风险
| 风险 | 缓解 |
|---|---|
| apply 中断半移动 | 逐文件 + 记录已成功；报告失败行；可再 preview |
| Wasm 插件 trap | 注册表已隔离；文档提示禁用插件复现 |
| 用户跳过 preview | CLI 要求 --yes 并打印将变更数 |
