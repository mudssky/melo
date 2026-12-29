# Sidecar 独立文件封面与歌词支持策略（方案已确认）

## Confirmed Decisions (2026-12-29)

1. **优先级保持 Sidecar 优先于内嵌**：外置独立文件修改轻便灵活、无需频繁重写音频本体，因此默认保持 **Sidecar 优先 > 音频内嵌**（同时保留配置项允许按需切回内嵌优先）。
2. **补齐 Sidecar 识别范围**：
   - **歌词**：在 `.lrc` / `.txt` 基础上，补齐逐字歌词格式扩展名（`.ttml` / `.qrc` / `.yrc` / `.eslrc` / `.lrcx`）及大小写不敏感匹配，直接对接前端 `@applemusic-like-lyrics/lyric` 逐字动效引擎；
   - **封面**：补齐两级查找——先找与单曲音频同名的 `<track>.(jpg|jpeg|png|webp)`，再回退目录级 `cover/folder/front/album/art.(jpg|jpeg|png|webp)`（大小写不敏感）。
3. **补齐写回与整理能力**：
   - 支持用户编辑/上传/刮削封面与歌词时按需选择「写回音频本体」或「保存为旁置 sidecar 文件」（`read_only` 曲库下走本地 Blob 覆盖层）；
   - 提供可选整理工具：「扫描曲库旁置 sidecar → 预览清单 → 一键打包内嵌进音频本体（原 sidecar 可选移入回收站或保留）」。

## 背景与源码现状

详见 [src/domain/library/assets.rs](file:///home/mudssky/projects/dev-workspace/apps/melo/src/domain/library/assets.rs)：已有 `find_sidecar_lyrics`（`.lrc`/`.txt`）与 `find_cover`（目录级小写固定名）。

## Checklist

- [x] 与用户确认 sidecar 优先策略、识别范围与写回/打包整理需求
- [x] 扩展 `assets.rs`：支持单曲同名封面、大小写不敏感匹配及 `.ttml`/`.qrc`/`.yrc`/`.eslrc`/`.lrcx` 逐字歌词 sidecar，并同步补齐 `sidecar_priority` 配置、增量指纹与 `/lyrics` 原文 `raw` 透传
- [x] 补齐 sidecar / 本地覆盖层保存与「一键打包内嵌进音频本体」API + Web 入口（严守只读保护、WebP 转码兼容与回收站安全边界）
- [x] 补齐单元测试与集成测试，通过 `pnpm qa` 与 `ser8` 实机部署验收
