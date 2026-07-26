# 实施：官方插件/歌词源产品化

## 依赖
- 已有 lrclib provider 与 settings 默认值。
- 测试模式：`src/domain/library/lyrics/tests.rs`。
- 文档落点：`docs/` 或根 `config` 示例；与 Wave2 `web-lyrics-cover` 展示对齐（可后合并验收）。
- Wasm host（`src/domain/plugin/**`）仅当文档化第二能力时触碰。

## 步骤
1. 审计 `lrclib.rs` / `provider.rs` / `song_lyrics` 合并顺序与错误类型；列缺口清单。
2. 补 SSRF/超时/启用门闩；单元测试 mock server（httpmock 或现有 test support）。
3. 确认 `fetch_from_enabled_providers_is_noop_when_disabled` 仍绿；加 enabled+mock 成功/失败例。
4. 更新 `config` 示例与用户文档：如何开启、隐私、失败时看什么日志。
5. （可选）只读 Web 显示「在线歌词：关/开」。
6. 若改 settings schema 默认值——**禁止**把 online 默认改 true。
7. 手动：实验配置开 lrclib → 无本地词曲请求 → 有词或清晰错误。

## 主要文件
| 路径 | 动作 |
|---|---|
| `src/domain/library/lyrics/lrclib.rs` |  hardening |
| `src/domain/library/lyrics/provider.rs` | 门闩/合并 |
| `src/domain/library/lyrics/tests.rs` | 测 |
| `src/core/config/settings.rs` | 仅文档化/必要校验 |
| `src/domain/plugin/**` | 可选第二能力 |
| `docs/**` 或 example config | 产品文档 |
| `apps/web/src/features/settings/*` | 可选只读 |

## 验证
```bash
cargo test -p melo --lib lyrics
cargo test fetch_from_enabled_providers
# 文档走读；无公网强制
```

## 风险
- 公网 flaky → CI 只跑 mock。
- 回滚：保持默认 disabled 即安全。

## 完成定义
- [ ] 文档可跟做开启 lrclib
- [ ] 开启后 mock/实网能拉词或明确错误
- [ ] 默认关闭不影响离线
- [ ] SSRF/超时有测或代码守卫
- [ ] 无插件市场范围蔓延
