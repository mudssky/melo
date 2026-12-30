# 播放页换肤抽屉信息架构重构（皮肤选择与配置解耦）

## Goal

按最终拍板的 **「顶部双 Tab（皮肤 ｜ 全局表现）+ 全局默认 / 单皮肤按需覆写」** 架构重构 `PlayerSkinDrawer` 与 `playerSkinStore`，兼顾皮肤列表长期扩展性与个性搭配自由度：

1. **顶部固定双 Tab（不随皮肤增长被推到底部）**：
   - `皮肤` Tab：纯净 2 列皮肤画廊（带微缩视觉舞台预览、选中标记与专属覆写角标）；全部皮肤卡片右下角均提供小铅笔定制按钮。
   - `全局表现` Tab：集中配置跨全部皮肤共享的默认歌词动效、歌词模糊程度与 5 档音频频谱，实时预览。
2. **全局默认 + 单皮肤按需覆写（Inherit + Override）**：
   - **单皮肤固有外观**（背景浅/深、背景跟随主题色、封面与歌词版式）：在支持背景定制的皮肤内独立记忆；
   - **全局表现覆写**（歌词动效、歌词模糊程度、音频频谱）：全部皮肤默认「跟随全局」，点进任意皮肤的小铅笔二级页均可单独覆写该皮肤专属搭配，并支持单项一键「恢复跟随全局」或顶部「重置」。

## Acceptance Criteria

- [x] `playerSkinStore` 拆分全局默认（`globalLyricsMotion` / `globalLyricsBlur` / `globalSpectrumStyle`）与单皮肤配置/可选覆写（`skinConfigs`），自动投影当前生效值并兼容旧 `localStorage` 迁移
- [x] `ImmersivePlayer` 全部 4 套皮肤自动消费「单皮肤覆写优先，缺省继承全局」的生效配置
- [x] `PlayerSkinDrawer` 落地顶部固定双 Tab（`皮肤` ｜ `全局表现`）与统一的单皮肤二级定制页（含跟随全局态标注、恢复跟随全局与单皮肤重置）
- [x] 更新 `playerSkinStore.test.ts` 与 `PlayerSkinDrawer.test.tsx` 单测，通过全量 `pnpm qa` 并热部署至 `ser8`
