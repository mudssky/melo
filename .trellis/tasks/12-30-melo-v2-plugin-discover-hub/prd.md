# 类书源插件发现页与在线试听增强（Phase 2）

## Goal

在 Phase 1（`12-30-melo-v2-plugin-sources-and-metadata-workbench`）完成插件沙箱底座与聚合刮削工作台后，进一步把类书源「发现页」体验补齐：

1. **可选 `discover` 能力契约**：支持插件提供榜单分组、推荐歌单分类标签、分页歌单/榜单曲目列表（参照 `reference/github/maotoumao/MusicFree/src/types/plugin.d.ts`）。
2. **宿主预制发现页 UI**：在 Web / 桌面端统一渲染多源发现页、歌单预览与一键导入/收藏，插件不编写前端页面。
3. **鉴权边界**：延续 Phase 1 约定，仅复用 `config_schema` 表单托管可选 Cookie/偏好，**不做扫码登录**。

## Depends On

- `12-30-melo-v2-plugin-sources-and-metadata-workbench`（Phase 1 底座与刮削工作台）
