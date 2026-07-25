# 在线歌词抓取与 LRC 结构化入库

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §14.2、歌词相关章节  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P2

## 目标
在本地歌词缺失时可选在线抓取，并将 LRC 解析为时间轴结构入库。

## 范围

### In scope
- 可插拔 lyrics provider
- LRC 解析与结构化存储
- TUI/Web 按进度高亮（消费方）

### Out of scope
- 强制联网
- 付费歌词源默认集成

## 验收草案
- [ ] 无本地歌词时可配置 provider 抓取
- [ ] 时间轴可查询且测试覆盖解析边界

## 可能涉及文件
- `src/domain/library/lyrics*`
- `src/core/db`
- `tests`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
