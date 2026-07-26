# Notes · cli-machine-contract

## 决策
- 默认 `OutputFormat::Pretty`：兼容既有 pretty JSON 输出与 `cli_remote` 断言。
- Agent 显式 `--format json` / 前导 `--json` 获取 compact JSON。
- 失败统一 stderr envelope；Human 模式保留纯文本 reason/hint。
- 退出码：0 成功 / 1 api|internal / 2 usage / 3 daemon_unavailable / 4 transport。

## 退出码表
| code | 含义 |
|---|---|
| 0 | 成功 |
| 1 | api_error / internal |
| 2 | usage（缺参数、非法 format 等） |
| 3 | daemon_unavailable |
| 4 | transport / 协议解析 |

## 样例 JSON error
```json
{"ok":false,"code":"daemon_unavailable","api_code":0,"message":"daemon is unavailable","hint":"run `melo daemon start`"}
```

```json
{"ok":false,"code":"api_error","api_code":1101,"message":"unsupported_open_format","hint":""}
```

## 验证
- `cargo test -q --lib cli::output::`
- `cargo test -q --test cli_machine_contract`
- `cargo test -q --test cli_remote --test cli_help --test cli_library --test cli_playlist --test cli_control_plane`
