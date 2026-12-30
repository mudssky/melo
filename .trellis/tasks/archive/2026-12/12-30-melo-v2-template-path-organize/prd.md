# 按模板整理曲库路径（预览 Diff 与音频/Sidecar 成组原子移动）

## Goal

将「路径/文件名整理」与日常「歌曲元数据编辑」彻底解耦：日常修改标题、艺人或专辑时不改动磁盘路径，避免断链、文件锁冲突和网盘重复上传；在需要统一整理曲库目录时，提供显式、可预览、可安全执行的按模板整理工具（支持后端统一服务、HTTP API、CLI 与 Web UI）。

## 已确认设计决策（1A + 2A + 3A + 4A）

1. **模板语法、变量、清洗与冲突策略（1A）**：
   - 轻量确定性 `{{var}}` 模板语法（模板不含音频后缀，自动保留原文件扩展名）。
   - 支持变量：`{{artist}}`、`{{album_artist}}`（缺省回退 `artist`）、`{{album}}`、`{{title}}`、`{{track_number}}`（默认 2 位补零，支持 `{{track_number:N}}`）、`{{disc_number}}`、`{{year}}`、`{{genre}}`、`{{format}}`、`{{top_dir}}`（保留当前所属根下的顶层目录）、`{{parent_dir}}`（保留当前父目录相对路径）、`{{playlist}}`（歌曲归属的主歌单名，多歌单取首个并提示）。
   - 缺失字段回退：`artist`/`album_artist` → `Unknown Artist`、`album` → `Unknown Album`、`title` → 原文件名主干、`playlist` → `Unassigned`；可选数值字段（`track_number`/`disc_number`/`year`）缺失时自动折叠相邻分隔符（如 `{{track_number}} - {{title}}` 变为 `{{title}}`）。
   - 跨平台路径清洗（对齐真实曲库 `config.yaml` 经验）：替换 `/ \ : * ? " < > |` 与控制字符为 `_`，清理每段首尾空白、前导 `.` / `-` 与尾部 `.`，规避 Windows 保留文件名（`CON`/`PRN`/`AUX`/`NUL`/`COM1..9`/`LPT1..9`），保留中日韩原文不做 `asciify`，单段安全截断并严禁 `..` 路径穿越。
   - 内置常用预设模板：`{{album_artist}}/{{album}}/{{track_number}} - {{title}}`、`{{artist}}/{{album}}/{{title}}`、`{{top_dir}}/{{title}} - {{artist}}`、`{{artist}}/{{title}}`、`{{title}} - {{artist}}`。
   - 冲突策略：源路径与目标路径一致时标为 `unchanged`（严格幂等）；多首歌冲突或目标磁盘已被其他文件占用时按 `suffix`（默认，追加 `(2)` / `(3)`）或 `skip` 跳过，绝不静默覆盖。

2. **整理范围与目标根目录（2A）**：
   - 默认在每首歌各自所属的 `library_root` 内原地重组；
   - 支持按 `root_id` / `song_ids` 缩小整理范围，并支持可选 `target_root_id` 跨已注册曲库根归档；目标根必须已在 `library_roots` 注册。

3. **Sidecar 成组原子移动、跨卷校验与失败回滚（3A）**：
   - 单曲同名 Sidecar 全集联动：查找同目录下所有主干名匹配（精确或大小写不敏感）的歌词（`ttml/yrc/qrc/eslrc/lrcx/lrc/txt`）与单曲封面（`jpg/jpeg/png/webp`）一并成组重命名/移动。
   - 目录共享封面（`cover/folder/front/album/art`）绝不直接 `mv` 走；默认保留原地，提供可选 `copy_dir_cover`（默认 `false`）在目标目录无封面时顺手复制一份。
   - 同卷优先 `fs::rename`（仅大小写变化走两步临时名中转）；跨卷走 `copy 临时文件 -> SHA-256 整文件哈希校验 -> 原子 rename -> 清理源文件`。
   - 同一事务同步更新 SQLite：`songs.path`、`songs.relative_path`、`songs.root_id`、`songs.lyrics_source_path`、`songs.updated_at` 与 `artwork_refs.source_path`，保持 `songs.id`、`audio_hash`、歌单引用、喜欢/半星评分、播放记录与声学指纹完全不断链。
   - 单首曲目任一步失败自动逆序回滚该首已移出的磁盘文件；空目录清理为可选项 `prune_empty_dirs`（默认 `false`），仅向上清理源曲库根以内彻底变空的目录，绝不删除曲库根目录本身。
   - 严格复用 `LibraryRepository::resolve_path_read_only` 对源路径与目标路径双重只读校验：只读曲库仅允许 `preview`，禁止 `apply`（返回 403）。

4. **API + CLI + Web UI 闭环（4A）**：
   - HTTP API：`GET /api/library/organize/presets`、`POST /api/library/organize/preview`（返回明细、统计与 `plan_hash`）、`POST /api/library/organize/apply`（校验 `plan_hash` 与只读保护并执行）。
   - CLI：`melo library organize --template "..." [--root-id <id>] [--target-root-id <id>] [--song-id <ids>] [--conflict suffix|skip] [--prune-empty-dirs] [--copy-dir-cover] [--dry-run | --apply]`（默认 `--dry-run`）。
   - Web UI：接入 `LibraryMaintenanceModal` 第 3 个 Tab「路径整理」，提供预设选择、自定义模板输入与变量快捷插入、预览 Diff 列表（含联动 Sidecar 展示与状态筛选）、只读拦截跳转解锁与二次确认执行。

## Acceptance Criteria

- [x] 设计并实现路径模板渲染、缺失字段分隔符折叠、跨平台非法字符清洗与重名冲突消歧单元测试
- [x] 实现按模板整理的预览 Diff（`preview` + `plan_hash`）与成组原子执行（`apply` + 跨卷 SHA-256 校验 + 单首失败回滚）服务与 API，联动处理同名 Sidecar 封面/歌词并保持 `audio_hash`/歌单/评分/统计不断链
- [x] 严格遵守 `LibraryRepository::resolve_path_read_only` 统一只读真源保护，并在临时目录完成集成测试
- [x] 提供 CLI 子命令（`melo library organize`）及 Web UI 曲库维护弹窗「路径整理」标签页与前端单测
- [x] 刷新 OpenAPI 契约与前端类型定义，并通过 `pnpm qa`
