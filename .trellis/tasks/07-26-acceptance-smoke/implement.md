# 实施：验收冒烟

## 步骤
1. 新增 `scripts/acceptance/smoke-playback.*`
2. 支持 `MELO_BASE_URL`（默认 127.0.0.1:38123）
3. README 片段：`docs/roadmap-post-web-basic.md` 或 `scripts/acceptance/README.md`
4. 本机对 dev daemon 跑通

## 完成定义
PRD 验收勾完；脚本不依赖 `/Volumes` 写死路径（可 env）。
