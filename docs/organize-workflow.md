# Organize 日常工作流

将媒体库文件按规则整理到 `library.organize.base_dir` 下的目标路径。

**危险：apply 会在磁盘上 `rename` 文件。** 先在实验目录验证；默认只 preview（dry-run）。

## 前置

1. 配置 `config.toml`：

```toml
[library.organize]
base_dir = "/path/to/library-root"
conflict_policy = "first_match"

[[library.organize.rules]]
name = "anime"
priority = 100
match = { static_playlist = "AnimeSongs" }
template = "AnimeSongs/{{ title|sanitize }} - {{ artist|sanitize }}"
```

2. 歌曲已入库（`melo library scan …`），规则可匹配（playlist / 字段）。

3. daemon 在跑（CLI 经 HTTP）。

## 一条龙

```bash
# 1) 预览（默认 dry-run；可省略 --preview）
melo library organize --preview
# 或 JSON：melo --json library organize --preview

# 关注 summary：
#   total / movable / conflicts / skipped
# conflicts = 目标已存在，apply 不会覆盖

# 2) 确认 movable 与目标路径无误后执行
melo library organize --apply --yes

# 可选过滤
melo library organize --preview --song 12
melo library organize --apply --yes --rule anime
```

HTTP 等价：

```bash
curl -sS -X POST "$MELO/api/library/organize/preview" \
  -H 'content-type: application/json' \
  -d '{}'

curl -sS -X POST "$MELO/api/library/organize/apply" \
  -H 'content-type: application/json' \
  -d '{"song_id":null,"rule":null}'
```

CLI 的 `--yes` 只约束命令行；HTTP apply **没有**二次确认——请只对受信客户端开放（或配合 daemon-auth）。

## 响应语义

### Preview

- `items[]`：`song_id`, `rule_name`, `source_path`, `target_path`, `conflict`, `skipped`
- `summary`：`total`, `movable`, `conflicts`, `skipped`
- `skipped`：源缺失或源=目标
- `conflict`：目标已存在且与源不同 → **不会**在 apply 时覆盖

### Apply

- `applied`：主音频成功 rename + DB path 更新
- `skipped`：预览标记为 skipped 的行
- `failed[]`：`{ song_id, source_path, target_path, error }`
  - `target_exists`：冲突
  - `rename:…` / `create_dir:…` / `db:…` / `sidecar_rename:…`
- **逐文件继续**：单文件失败不回滚已成功项；可再 preview 后重试

## 安全边界

| 行为 | 说明 |
|---|---|
| 默认 dry-run | 无 `--apply` 只 preview |
| apply 确认 | CLI 必须 `--yes` |
| 冲突 | 不覆盖已有目标 |
| 源文件 | 不删除；是 rename |
| sidecar | 同名 `.lrc`/`.txt` 跟随；失败记入 `failed`，主文件已移动不回滚 |
| 自动定时 | **不支持**（本工作流范围外） |

## 失败后

1. 看 `failed[].error` 与路径。
2. 再 `organize --preview` 确认剩余 movable。
3. 需要时手工处理冲突文件后 `--apply --yes`。
4. 路径漂移可用再扫 / 库刷新对齐 UI。

## 相关

- API：`POST /api/library/organize/preview|apply`
- 规则实现：`src/domain/library/organize.rs`、`LibraryService::{preview,apply}_organize`
- 可选 Wasm hook：`organize_match`（trap 隔离）
