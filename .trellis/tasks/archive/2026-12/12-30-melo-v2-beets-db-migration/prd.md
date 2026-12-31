# beets `musiclibrary.db` 一次性只读迁移导入工具

## Goal

提供安全、只读、可预览的 beets 历史曲库迁移工具，帮助长期使用 beets 的用户将仅存于 `musiclibrary.db`（`items` 与 `item_attributes`）的历史分类资产一次性迁入 Melo，彻底摆脱外部私有数据库同步冲突风险。

## 核心设计要点

1. **严格只读解析 `musiclibrary.db`**：
   - 使用只读 SQLite 模式打开目标 `musiclibrary.db`（绝不写入原 beets 库）。
   - 读取 `items` 路径/元信息及 `item_attributes`（如 `playlist`、`vtubername`、`singername`、`llgroupname`、`lyrics_language`、`data_source` 等）。
2. **多级曲目匹配与预览 Diff**：
   - 优先按相对路径（自动兼容 Windows `D:/...` 与 Linux 挂载根目录前缀归一化）匹配，其次按标题+艺人+时长兜底匹配。
   - 必须先 `--dry-run` / `preview` 输出匹配率、未匹配项、即将创建的歌单/标签/自定义字段映射清单。
3. **灵活导入映射策略**：
   - `playlist` → 映射为 Melo 静态歌单和/或自定义标签（可选）；
   - `lyrics_language` → 回填 `songs.language`（当音频未显式声明时）或自定义字段；
   - `vtubername` / `singername` / `llgroupname` / `data_source` → 写入 `song_custom_fields`（并可选生成同名标签）。

## Acceptance Criteria

- [x] 实现 beets `musiclibrary.db` 只读解析与路径归一化匹配引擎（附临时目录单元测试）
- [x] 支持 `preview` / `--dry-run` 与 `--apply` 幂等导入，支持短 key 映射与跳过规则配置（默认跳过 `lyrics_language`，映射 `vtubername→vtuber`、`singername→singer`、`llgroupname/groupname→group`、`data_source→source`）
- [x] 提供 CLI 子命令（`melo library import-beets <db_path> --dry-run / --apply`）
- [x] 通过 `cargo clippy --tests -- -D warnings` 与单元测试，并完成真实曲库只读预览与幂等落库验收
