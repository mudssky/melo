# 实施：CLI 会话与曲目内容面

## 依赖

| 依赖 | 类型 | 说明 |
|---|---|---|
| `07-26-cli-machine-contract` | 硬 | emit/exit |
| `ApiClient::bootstrap` / `track_content` | 已有 | `src/cli/client.rs` |
| `07-26-cli-tools-catalog` | 软 | 补 catalog 行 |
| Web session-bootstrap / lyrics-cover | 并行只读 | 不改 Web |

与 `cli-playback-semantic-parity` **并行**（本任务动 Bootstrap/Track 命令块，对方动 Queue/Player）。

## 步骤

1. **args 设计落地**  
   - `Command::Bootstrap`  
   - `Command::Track { command: TrackCommand::Content { song_id: i64 } }`  
     或单层 `TrackContent { song_id }`——实现时选 clap 更清晰者，**锁定一种**写进 PR。
2. **run 绑定**  
   ```text
   Bootstrap → observe_read_only_daemon / daemon_client
            → client.bootstrap().await
            → emit_success(snapshot)
   Track content → client.track_content(song_id)
                 → emit_success
   ```
   只读优先 `observe_read_only_daemon`（与 `status`/`queue show` 一致）。
3. **catalog**  
   - `bootstrap`：openapi `/api/bootstrap`，GET，safe，不出声  
   - `track.content`：`/api/tracks/content`，GET，args song_id
4. **测试**  
   - `tests/cli_remote.rs`：spawn harness → bootstrap JSON 含约定键  
   - content：插入/已有 song → CLI 取回  
   - 非法 song_id → exit 1 + envelope（若 router 支持）
5. **help**  
   `tests/cli_help.rs` 可选断言 `bootstrap` 出现在 root help。
6. **文档**  
   roadmap 一句：恢复现场用 bootstrap，勿用 db query。

## 文件列表

| 文件 | 操作 |
|---|---|
| `src/cli/args.rs` | Bootstrap / Track 块 |
| `src/cli/run.rs` | 两臂 |
| `src/cli/tools_catalog.rs` | 两行 |
| `tests/cli_remote.rs` | 扩 |
| `tests/cli_help.rs` | 可选 |
| `src/cli/client.rs` | 通常 **零改** |

**禁止**改 `src/api/bootstrap.rs` 业务逻辑（除非缺 OpenAPI 登记且 Web 同意）。

## 验证命令

```bash
cargo test -q --test cli_remote
cargo test -q --test cli_help
# 手工：
# melo bootstrap --format json | jq .
# melo track content --song-id 1 --format json | jq .
```

窄测即可；跳过全仓 test。

## 完成定义（DoD）

- [ ] `melo bootstrap` 输出可解析 JSON，含 runtime/模式类关键字段
- [ ] `melo track content --song-id` 输出 TrackContent JSON
- [ ] 失败符合 A0 envelope/exit
- [ ] catalog 标记不出声、需 daemon
- [ ] 与 `status` 文案不互相覆盖
- [ ] `tests/cli_*` 覆盖主路径

## 回滚

删除命令臂与 args 变体；client 方法保留。

## 并行注意

- 勿改 QueueCommand/PlayerCommand（playback 任务）
- `run.rs` 大 match：按字母/命令块插入，减小 merge 痛
