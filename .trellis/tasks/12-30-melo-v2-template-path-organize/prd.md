# 按模板整理曲库路径（预览 Diff 与音频/Sidecar 成组原子移动）

## Goal

将「路径/文件名整理」与日常「歌曲元数据编辑」彻底解耦：日常修改标题、艺人或专辑时不改动磁盘路径，避免断链、文件锁冲突和网盘重复上传；在需要统一整理曲库目录时，提供显式、可预览、可安全执行的按模板整理工具（支持 CLI 与 Web UI）。

## 核心设计要点

1. **模板语法与清洗规则**：
   - 支持常见模板变量（如 `{{artist}}/{{album}}/{{track_number}} - {{title}}`、`{{title}}-{{artist}}` 等），兼容跨平台非法路径字符清洗、缺失字段回退（如 `Unknown Artist`）与重名冲突自动消歧。
2. **两阶段执行（必须先 Preview Diff）**：
   - `dry-run / preview`：输出每首曲目的 `源路径 -> 目标路径` 清单、附带联动移动的 Sidecar 文件列表（`.lrc/.ttml/.yrc/.qrc/.eslrc/.txt` 与同名封面图）、冲突与跳过原因。
   - `apply`：确认后成组原子移动/重命名音频文件与同名 Sidecar，并同步更新 SQLite 中的 `path` 与文件元信息，保持 `audio_hash`、歌单引用、喜欢/半星评分和听歌统计不断链。
3. **只读与安全保护**：
   - 严格受 `library.read_only` 与曲库根只读标记保护（只读曲库仅允许 preview，禁止 apply 移动原文件）。
   - 跨卷移动先复制并校验内容哈希，再安全清理源文件；空目录清理为可选项且默认关闭。

## Acceptance Criteria

- [ ] 设计并实现路径模板渲染、跨平台非法字符清洗与重名冲突消歧单元测试
- [ ] 实现按模板整理的预览 Diff（`preview`）与成组原子执行（`apply`）服务与 API，联动处理同名 Sidecar 封面/歌词并保持 `audio_hash`/评分/统计不断链
- [ ] 严格遵守 `library.read_only` 与根只读保护，并在临时目录完成集成测试
- [ ] 提供 CLI 子命令（如 `melo library organize --template ... --dry-run / --apply`）及可选 Web UI 预览入口
- [ ] 刷新 OpenAPI 契约并通过 `pnpm qa`
