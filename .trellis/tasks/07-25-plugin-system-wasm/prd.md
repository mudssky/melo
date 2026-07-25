# 对外插件系统（Wasm 边界）

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §15、§14.2  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P3

## 目标
对外插件 SDK：优先 Wasm 沙箱，挂接 metadata/smart/organize/import hooks。

## 范围

### In scope
- 插件清单与生命周期
- Wasm host ABI
- 示例插件

### Out of scope
- Rust 原生 .so/.dll 插件 ABI（明确不做为一期方向）

## 验收草案
- [ ] 示例插件可改变一条可观测行为
- [ ] 崩溃隔离

## 可能涉及文件
- `新 crates/plugins`
- `hooks`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
