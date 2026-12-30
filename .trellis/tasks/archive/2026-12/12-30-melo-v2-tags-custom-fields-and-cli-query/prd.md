# 标准扩展音乐标签、可搜索复用自定义标签、灵活字段、音频全字段嵌入与智能拉歌工作台

## Goal

围绕「行业标准规范优先 + 自定义标签可搜索复用与层级匹配 + 全字段可原子嵌入音频本体 + 一套查询语法打通曲库/智能歌单/CLI + 面向人类的 v2 可视化拉歌工作台」打造长期可扩展的曲库元数据、标签与检索底座。

## 已确认设计决策（1A + 2A + 3A + 4A + v2 精修原型 + 全字段嵌入 & CLI modify）

1. **标准音乐规范扩展列（1A）**：
   - 在 `songs` 主表新增高频检索/排序/模板标准列：`year`（单曲发行年，查询时 `COALESCE(songs.year, albums.year)`）、`bpm`、`language`（`TLAN`/`LANGUAGE`）、`grouping`（`TIT1`/`GROUPING`/`©grp`）、`comment`、`composer`、`lyricist`、`arranger`、`compilation`、`musicbrainz_track_id`、`isrc`。
   - `LoftyMetadataReader` 扫库自动读取全部标准扩展字段，同时自动双向读取音频内的 `MELO_TAGS`/`MELO_TAG` 扩展标签和 `MELO_FIELD_*` 自定义字段（以及通用只读自定义文本帧）。
2. **独立可搜索复用的自定义标签词典 + 灵活字段（2A）**：
   - 建 `tags(id, name, normalized_name UNIQUE, color, description, created_at, updated_at)` 与 `song_tags(song_id, tag_id, created_at)`。
   - 支持层级标签名（如 `Vtuber/AZKi`、`语言/日语`）：搜索 `tag:Vtuber` 自动命中 `Vtuber` 及所有 `Vtuber/*` 子标签，精确查 `tag:Vtuber/AZKi` 仅命中该层。
   - 支持前缀/子串联想搜索（按曲目引用数排序复用）、改色、重命名与合并同义标签。
   - 建 `song_custom_fields(song_id, field_key, field_value, source, updated_at)` 及 `(field_key, field_value)` 索引，记录曲库自定义键值对并支持发现已有键名与值联想。
3. **全字段原子嵌入音频本体 & 物理目录落点（3A + Q5）**：
   - 日常打标与改自定义字段默认快写 SQLite（不反复改动 30MB FLAC 触发网盘同步）；提供单曲/批量显式「原子嵌入音频本体」能力（严格受 `LibraryRepository::resolve_path_read_only` 保护），将标准扩展帧 + `MELO_TAGS` + `MELO_FIELD_<KEY>` 写入 ID3v2 / Vorbis / MP4 规范扩展槽，扫库时自动还原。
   - 路径整理引擎升级：新增 `{{grouping}}`、`{{bpm}}`、`{{language}}`、`{{tag}}` 与 `{{field.<key>}}` 模板变量；同时支持可选的**有序条件路径规则（`rules: [{ query, template }]`）**，按首条命中规则决定物理目录落点（兜底使用主 `template`），并在预览 Diff 中标出命中的规则序号。
4. **统一 `SmartQuery`、CLI（含 `melo library modify`）与 v2 可视化智能拉歌工作台（4A + Q6）**：
   - `SmartQuery` 新增：`tag:`（支持层级前缀）、`-tag:`（排除）、`bpm>=`/`bpm<=`/`bpm:min..max`、`lang:`、`grouping:`、`format:`、`dir:`、`composer:`、`lyricist:`、`arranger:`、`comment:`、`field.<key>:`。
   - CLI 新增：
     - `melo library ls [query] [--sort ...] [--desc] [--limit N] [--offset N] [--fields ...]`
     - `melo library modify <query> [--song-id ...] [--set k=v] [--add-tag ...] [--remove-tag ...] [--set-field k=v] [--unset-field k] [--embed] [--dry-run | --apply]`
     - `melo tags list|create|rename|merge|delete|add|remove`
     - `melo library fields get|set|unset`
     - `melo playlist create-smart <name> --query "<smart_query>"`
   - Web UI（按已验收的 **v2 融合精修原型** 落地）：
     - **智能拉歌单 & 规则构造器弹窗**（从「曲库」与「歌单」顶栏一键唤起）：双栏布局、已选标签置顶（点击切含/排）、搜索联想 + 「常用 Top / 层级分组树」紧凑浏览、BPM 体感档位（慢歌/中速/轻快/高燃 + 可选微调数值）、带搜索的分组式「＋ 添加筛选条件」菜单（听感评价 / 标准属性 / 动态自定义字段）、实时命中预览与排序、一键「复制给 CLI」、「立即拉歌播放（临时队列）」、「随机拉起队列」与「保存为智能歌单」。
     - **歌曲编辑抽屉增强**：支持编辑标准扩展字段（年份/BPM/语言/Grouping/词曲编/备注等）、可搜索复用标签胶囊增删、自定义 KV 字段编辑，以及「将当前全部标签与字段原子嵌入音频文件」按钮。
     - **标签管理面板**：查看标签曲目计数、新建/配色/重命名/合并/删除。

## Acceptance Criteria

- [x] SQLite 迁移补齐标准扩展列、`tags`、`song_tags`、`song_custom_fields` 及索引
- [x] `LoftyMetadataReader` 与 `tag_writer` 支持标准扩展字段与 `MELO_TAGS` / `MELO_FIELD_*` 双向读写及原子嵌入保护
- [x] 实现标签词典（含层级匹配、搜索复用、重命名/合并）、自定义字段与 `melo library modify` 批量修改/嵌入服务与 API
- [x] 扩展 `SmartQuery` 与路径整理引擎（支持 `{{grouping}}`/`{{field.<key>}}` 与有序条件路径规则 `rules`）
- [x] 新增 CLI 命令（`melo library ls` / `melo library modify` / `melo library fields` / `melo tags` / `melo playlist create-smart`）
- [x] 落地 v2 精修版 Web 智能拉歌构造器弹窗、标签管理与歌曲抽屉全字段编辑，补充前后端测试、刷新 OpenAPI 并通过 `pnpm qa`
