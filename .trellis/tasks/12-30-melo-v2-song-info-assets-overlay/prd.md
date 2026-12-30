# 歌曲信息编辑、外置/内嵌独立策略、只读覆盖层与 Sidecar CLI

## Goal

围绕「默认高性能不碰原文件、按需内嵌/写回、只读零触碰原文件」的个人曲库工作流，统一前后端与 CLI 的歌曲信息编辑体验：

1. **统一入口文案与抽屉分区**：
   - 沉浸式播放页、曲目列表与空态提示统一改称「编辑歌曲信息」（不再误导为“仅编辑内嵌标签”）。
   - 编辑抽屉清晰区分「基础元数据（标题/艺人/专辑/流派）」与「封面与歌词（标明当前来源：外置 Sidecar / 音频内嵌 / 本地覆盖层）」。
2. **三类信息全部支持可配保存策略**：
   - **基础元数据（标题/艺人/专辑/流派）保存策略**（可配）：
     - `overlay`（**快速本地覆盖层**：毫秒级写入 SQLite 覆盖层，不改原音频、不触发网盘重传、不撞文件占用锁，增量扫描自动保留覆盖层，并记入待同步清单支持按需批量原子写回）；
     - `embedded`（**直接原子写回音频本体**：可写曲库下直接原子写回，只读曲库下自动安全回落到 `overlay` 不改原文件）。
   - **封面与歌词各自独立保存策略**（可配）：
     - `sidecar`（**默认**：性能最好，秒级写入独立文件，且读取优先级高于内嵌；只读曲库下自动回落 `overlay`）；
     - `embedded`（原子写回音频本体）；
     - `follow`（智能跟随当前来源：原为内嵌则写内嵌，原为外置则写外置，为空时回落 `sidecar`）。
   - 在配置层与设置页提供持久化配置，并在编辑抽屉允许单次覆盖。
   - **明确约束**：编辑标题/艺人等基础元数据**绝不**自动重命名或移动磁盘文件路径（路径整理归独立任务 `12-30-melo-v2-template-path-organize`）。
3. **显式按需同步 / 批量内嵌（UI + CLI）**：
   - **Sidecar 检测与内嵌**：
     - `melo library sidecars scan [--root-id N] [--limit N] [--format json]`：检测哪些曲目存在待内嵌的外置封面/歌词；
     - `melo library sidecars pack [--root-id N] [--song-id N...] [--dry-run] [--after keep|trash] [--format json]`：批量原子内嵌进音频文件，打包后支持保留或移入回收站（严禁永久硬删）。
   - **覆盖层标签写回同步**：
     - 复用并扩展 `/api/storage/overlays` 与 `/api/storage/overlays/writeback`（以及对应 CLI 子命令如 `melo library overlays list / writeback --dry-run`），支持预览待写回的 SQLite 覆盖层标签/封面/歌词并按需一键原子写回原音频本体。

## Acceptance Criteria

- [ ] 前端所有入口（`ImmersivePlayer`、`TrackTable`、`TagEditorDrawer` 等）文案统一为「编辑歌曲信息」，无误导性“仅内嵌”措辞
- [ ] 后端与前端支持基础元数据（`overlay` / `embedded`）、封面（`sidecar` 默认 / `embedded` / `follow`）与歌词（`sidecar` 默认 / `embedded` / `follow`）各自独立可配保存策略，并在抽屉内清晰展示当前来源与落盘目标
- [ ] 支持基础元数据写入 SQLite 本地覆盖层（只读曲库自动回落，可写曲库按策略可选），重扫曲库后不丢失，并提供待写回预览与显式批量原子写回原音频本体能力
- [ ] CLI 实现 `melo library sidecars scan` / `pack`（含 `--dry-run` 与 `--after keep|trash`）与覆盖层写回入口，同步更新 `melo tools` 目录与 OpenAPI 契约
- [ ] 补齐 Rust 单元测试/集成测试与 Web 单测（严禁触碰真实曲库目录，测试均在临时目录执行），通过 `pnpm qa`
