# 设计：官方插件/歌词源产品化

## 1. 目标与决策
在现有 provider / Wasm 边界上，交付 **可文档化开关的官方能力**，优先 **lrclib 歌词源**（代码已在 `src/domain/library/lyrics/lrclib.rs` + `provider.rs`）。  
策略：**先内置 provider 产品化**，Wasm 市场不做；避免只留接口无闭环。

## 2. 现状锚点
- 配置：`library.lyrics.online_enabled` 默认 false；`library.lyrics.providers.lrclib.enabled` 默认 false；`base_url=https://lrclib.net`；`timeout_ms=5000`（`src/core/config/settings.rs`）。
- 拉取：`fetch_from_enabled_providers`；禁用时 no-op（已有测）。
- 本地词优先：嵌入/sidecar → 再考虑在线（实施时核对 `song_lyrics` 合并顺序，保持离线优先）。

## 3. 产品化内容
1. **配置示例**：`config.example.toml` 或文档片段写清三开关与隐私。
2. **可观察错误**：超时/DNS/非 2xx → 日志（受 `log_provider_calls`）+ API 不把堆栈回给客户端；lyrics 响应保持降级空词。
3. **SSRF 收紧**：仅允许配置的 `base_url` host；拒绝重定向到内网（若客户端跟随 redirect，须限制）。
4. **开关默认关**：开启后网络允许时应能拉到词或返回明确 provider 错误类别。
5. 可选第二能力：仅当 lrclib 闭环完成后评估（时间戳模板插件已存在则文档化启用，不强制第二歌词源）。

## 4. 与 Web
- `web-lyrics-cover` 只展示已解析词；本任务保证 **开启配置后入库/请求路径** 能填词。
- 不在 Web 设置页做完整 provider 编辑器一期；只读 config 可显示 online 开关状态（可选）。

## 5. 边界
- 无第三方插件市场、无任意 ABI .so。
- 不默认开启外网。
- 不改播放语义。

## 6. 风险
| 风险 | 缓解 |
|---|---|
| 默认开外网泄隐私 | 双开关默认 false；文档强调 |
| SSRF | host allowlist = 配置 URL |
| 测试依赖公网 | mock HTTP；可选 `#[ignore]` 网络测 |
| 与本地词覆盖 | 合并策略：本地非空不覆盖除非 force（定稿写进 design 实施注释） |
