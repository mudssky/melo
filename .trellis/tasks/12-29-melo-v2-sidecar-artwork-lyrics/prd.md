# Sidecar 独立文件封面与歌词支持策略讨论（规划讨论）

## 背景与源码现状盘点

经过核查 [src/domain/library/assets.rs](file:///home/mudssky/projects/dev-workspace/apps/melo/src/domain/library/assets.rs)，Melo 后端其实已经具备基础的 sidecar 读取骨架：

1. **歌词 sidecar（已支持基础同名 `.lrc` / `.txt`）**：
   - `find_sidecar_lyrics` 查找与音频同目录、同主文件名的 `.lrc` 和 `.txt` 文件；
   - 当前默认优先级为 `DEFAULT_LYRICS_PRIORITY = ["sidecar_lrc", "sidecar_txt", "embedded"]`（sidecar 优先于内嵌，可在配置中覆盖）。
2. **封面 sidecar（已支持目录级通用封面名）**：
   - `find_cover` 在音频所在目录查找 `cover` / `folder` / `front` / `album` / `art` 搭配 `.jpg` / `.jpeg` / `.png` / `.webp`；
   - **当前尚未支持**与单曲音频同名的独立封面图（如 `晴天.flac` 旁的 `晴天.jpg` / `晴天.png`），也未处理大小写不敏感匹配（Linux 上 `Cover.jpg` 不会命中 `cover.jpg`）。
3. **尚未打通的能力**：
   - 逐字歌词 sidecar 扩展名：尚未扫描 `.ttml` / `.qrc` / `.yrc` / `.eslrc` / `.lrcx`；
   - **与「音频内嵌为真源」的协同**：Web/桌面端编辑或在线刮削歌词与封面时，目前只走音频内嵌写回，没有区分「内嵌优先 vs 旁置优先」的显式设置，也没有「一键把 sidecar 封面/歌词合并打包进音频本体」的整理工具。

## 待确认问题（Discussion Points）

1. **优先级方向**：
   - **A（内嵌优先，sidecar 兜底）**：更契合 Melo「音频文件即真源、把封面歌词打包进音频」的理念，只有音频无内嵌时才读旁置文件；
   - **B（保持 sidecar 优先于内嵌）**：方便用户放一个外部 `.lrc` 或 `cover.jpg` 临时覆盖而不修改音频本体（尤其在 `read_only = true` 曲库下）；
   - 注：无论选 A 还是 B，底层配置都保留可切换。
2. **sidecar 识别范围补齐**：
   - **封面**：补齐「同名 `<track>.(jpg|jpeg|png|webp)` → 目录级 `cover/folder/front/album/art.*`（不区分大小写）」两级查找？
   - **歌词**：在 `.lrc`/`.txt` 基础上，顺手补齐逐字格式扩展名（`.ttml` / `.qrc` / `.yrc` / `.eslrc`）识别，直接喂给新上线的 `@applemusic-like-lyrics/lyric` 逐字引擎？
3. **写回与整理策略**：
   - Web/桌面端上传或刮削封面/歌词时，坚持默认写回音频本体（只读曲库走本地 Blob 覆盖层），还是允许用户选择「导出/保存为旁置 `.lrc`/`cover.jpg`」？
   - 是否需要一个可选工具：「扫描曲库里的 sidecar 文件 → 预览 → 一键打包内嵌进音频本体（原 sidecar 移入回收站或保留）」？

## Checklist（讨论定稿后再拆实施）

- [ ] 确认默认优先级（内嵌优先 vs sidecar 优先）
- [ ] 确认同名封面、大小写不敏感匹配及逐字歌词扩展名清单
- [ ] 确认 sidecar 写回/一键打包内嵌的交互边界
- [ ] 实现并补齐单元/集成测试，通过 `pnpm qa`
