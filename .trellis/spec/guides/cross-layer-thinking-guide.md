# 跨层思考指南

> **目的**：实现前先想清楚跨层数据流。

---

## 问题

**多数 bug 发生在层边界，而不是层内部。**

常见跨层 bug：

- API 返回格式 A，前端期望格式 B
- 数据库存 X，service 转成 Y 却丢数据
- 多层用不同方式实现同一逻辑

---

## 实现跨层功能之前

### 步骤 1：画出数据流

梳理数据如何移动：

```text
Source → Transform → Store → Retrieve → Transform → Display
```

对每个箭头问：

- 数据是什么格式？
- 可能哪里出错？
- 谁负责校验？

### 步骤 2：识别边界

| 边界 | 常见问题 |
|------|----------|
| API ↔ Service | 类型不匹配、缺字段 |
| Service ↔ Database | 格式转换、null 处理 |
| Backend ↔ Frontend | 序列化、日期格式 |
| Component ↔ Component | Props 形状变化 |

对 Melo：更常是 **API ↔ CLI/TUI**、**Domain ↔ DB**、**Daemon ↔ 客户端**。

### 步骤 3：定义契约

对每个边界：

- 精确输入格式是什么？
- 精确输出格式是什么？
- 可能出现哪些错误？

---

## 常见跨层错误

### 错误 1：隐含格式假设

**坏**：不核对就假设日期格式

**好**：在边界做显式格式转换

### 错误 2：校验散落各处

**坏**：多层重复校验同一件事

**好**：在入口校验一次

### 错误 3：泄漏的抽象

**坏**：组件知道数据库 schema

**好**：每层只认识邻居

### 错误 4：每个消费者都解析同一 payload

**坏**：命令读 JSONL event 时内联 cast 字段：

```typescript
const thread = (ev as { thread?: string }).thread;
const labels = (ev as { labels?: string[] }).labels;
```

看起来局部，实则每个消费者拥有私有事件契约。下次加字段只会改一个命令、漏另一个。

**好**：在事件边界解码一次，再导出类型化 projection：

```typescript
if (!isThreadEvent(ev)) return false;
return ev.thread === filter.thread;
```

**规则**：对 append-only log、JSON 流、RPC payload 或配置文件，为下列内容设唯一所有者：

- event / payload 类型定义
- 从 `unknown` 出发的 type guard 与 normalization
- UI 命令使用的 metadata projection
- 从真相源回放状态的 reducer

渲染代码可以格式化字段，但不得重新定义 payload 契约。

---

## 跨层功能检查清单

实现前：

- [ ] 已画出完整数据流
- [ ] 已识别所有层边界
- [ ] 已定义各边界格式
- [ ] 已决定校验发生在哪里

实现后：

- [ ] 用边界情况测过（null、空、非法）
- [ ] 核实各边界错误处理
- [ ] 检查数据能否 round-trip
- [ ] 检查消费者 import 共享 decoder / projection，而不是本地 cast payload 字段
- [ ] 检查派生状态回指源事件标识（`seq`、`id`、`version`），而不是另造第二套 cursor

---

## 跨平台模板一致性

在 Trellis 中，命令模板（如 `record-session.md`）存在于**多个平台**，内容相同或近乎相同。这是跨层边界。

### 检查清单：修改任一命令模板后

- [ ] 找到所有平台上的同名命令：`find src/templates/*/commands/trellis/ -name "<command>.*"`
- [ ] 更新所有平台副本（Markdown `.md` 与 TOML `.toml`）
- [ ] Gemini TOML：注意行续写（`\\` vs `\`）与三引号字符串
- [ ] 运行 `/trellis:check-cross-layer` 确认无遗漏

**真实例子**：在 Claude 侧把 `record-session.md` 改成 `--mode record`，却忘了 iFlow、Kilo、OpenCode、Gemini —— 被跨层检查抓住。

---

## 生成型运行时模板的升级一致性

有些生成文件既是文档也是运行时输入。在 Trellis 中，`.trellis/workflow.md` 会被 `get_context.py`、`workflow_phase.py`、SessionStart 过滤器和 per-turn hooks 解析。模板变更必须同时验证 fresh init 与 upgrade 路径。

### 检查清单：修改运行时解析模板后

- [ ] 找出所有读取该模板的运行时解析器，而不只是安装它的写入器
- [ ] 检查相关语法是否落在明显托管区域（如 tag block）之外
- [ ] 验证 fresh `init` 输出，以及写入较旧 `.trellis/.version` 的版本化 `update` 场景
- [ ] 用较旧的 pristine 模板 fixture 做升级回归，断言安装后达到当前打包形态
- [ ] 更新拥有该运行时契约的后端 spec

**真实例子**：Codex inline 模式把 workflow 平台标记从 `[Codex]` / `[Kilo, Antigravity, Windsurf]` 改成 `[codex-sub-agent]` / `[codex-inline, Kilo, Antigravity, Windsurf]`。fresh init 正确，但 `trellis update` 只合并 `[workflow-state:*]` 块，块外旧标记被保留。结果：升级项目拿到新 hook 脚本却仍是旧 workflow 路由，`get_context.py --mode phase --platform codex` 可能返回空的 Phase 2.1 细节。

---

## 版本化文档边界

版本化文档是跨层边界：源路径、`docs.json` 版本路由、渲染出的版本选择器必须描述同一发布线。

### 检查清单：编辑版本化文档前

- [ ] 明确目标发布线：stable、beta 或 RC
- [ ] 确认编辑的 MDX 路径匹配该线：
  - stable：`docs-site/{start,advanced,...}` 与 `docs-site/zh/{start,advanced,...}`
  - beta：`docs-site/beta/**` 与 `docs-site/zh/beta/**`
  - RC：`docs-site/rc/**` 与 `docs-site/zh/rc/**`
- [ ] 确认 `docs.json` 导航把版本标签指到相同路径
- [ ] 提交前在对侧树 grep 发布线特有术语
- [ ] 把出现在 root 发布路径下的 beta 内容当作源路径 bug，而不是渲染 bug

**真实例子**：仅 beta 的任务工作流变更把 `prd.md` + `design.md` + `implement.md`、创建任务同意、Codex 模式 banner 写进了 root `start/` 与 `advanced/`。文档站随后在 Release 选择器下提供 0.6 beta 行为。修复是恢复 root 发布文档，把 0.6 内容移到 `beta/` 与 `zh/beta/`，并对 root 发布树做 beta 标记 grep 审计。

**真实例子**：Codex inline 模式改了 workflow 平台标记后，fresh init 正确，但 `trellis update` 只合并 `[workflow-state:*]`，块外旧标记保留。升级项目有新 hook 却是旧路由。

---

## 模式探测（Probe）检查清单

当 CLI 通过探测远端资源自动判模式时（例如检查 `index.json` 是否存在以决定 marketplace vs 直接下载）：

### 实现前

- [ ] 所有使用探测结果的代码路径都会跑 probe（interactive、`-y`、各种 `--flag` 组合）
- [ ] 区分 404 与瞬时错误 —— 不要都当成「未找到」
- [ ] 瞬时错误应 **中止或重试**，绝不能静默切模式
- [ ] 上下文变化时（如用户切换源）**重置**共享状态（缓存、预取数据）
- [ ] **捷径路径**（如 `--template` 跳过选择器）必须与探测路径同等错误处理质量 —— 检查下游是否调用了 catch-all 包装

### 实现后

- [ ] 从探测结果到模式决策分支全路径追踪 —— 无 fallthrough
- [ ] 外部格式契约（giget URI、裸 URL）有测试，或至少以注释文档化
- [ ] 元数据读取消费完整响应或用流式解析 —— 绝不要把固定大小前缀当完整 JSON
- [ ] 从解析片段重建复合标识时，确认**所有**字段都在且位置正确（如 `provider:repo/path#ref` 而不是 `provider:repo#ref/path`）
- [ ] 确认捷径后调用的 **action 函数** 内部没有旧 catch-all fetch —— 需要错误区分时必须用 probe 质量变体

**真实例子**：自定义 registry 流程三轮评审共 8 个 bug：(1) probe 只在 interactive 跑；(2) 瞬时错误落到错误模式；(3) giget URI `#ref` 位置错；(4) 预取模板跨源泄漏；(5) `--template` 捷径绕过 probe，但 `downloadTemplateById` 内部仍用 catch-all `fetchTemplateIndex`，超时变成「Template not found」。

**真实例子**：Agent 会话更新提示用 `response.read(4096)` 取 npm `latest` 元数据并当完整 JSON 解析。`@mindfoldhq/trellis` 包元数据超过 4 KB，JSON 被截断、解析静默失败，首次会话注入没有更新提示。修复：解析前读完完整响应，并加回归：在 `version` 后跟 8 KB 元数据尾巴。

---

## 何时写流程文档

在下列情况写详细流程文档：

- 功能跨 3+ 层
- 多团队协作
- 数据格式复杂
- 该功能以前出过 bug

---

## Event Log / Projection 边界

Append-only log 是跨层契约。单个事件会经过：

```text
CLI input → event writer → events.jsonl → reader → filter → reducer → display
```

### 检查清单：新增 event kind 或字段后

- [ ] 把 event kind 加进中心 taxonomy
- [ ] 在 event 层增加类型化变体或 type guard
- [ ] 为来自用户输入或 JSON 的数组/对象字段加 normalization helper
- [ ] 仅在 event writer 分配 `seq` / `id`
- [ ] filter 与 reducer 消费类型化 event guard，而不是本地 cast
- [ ] 展示代码消费 reducer 输出或类型化 event，而不是原始 JSON
- [ ] 至少一条回归证明历史回放与实时过滤使用同一 filter 模型

**真实例子**：Thread channel 增加了 `kind: "thread"`、`description`、`context`、labels 与 `lastSeq`。首版能正确回放 thread 状态，但若干命令仍用本地 cast 重解析 payload。修复是让核心 event 层拥有 `ThreadChannelEvent` 与 `isThreadEvent`，让 `reduceChannelMetadata` 成为唯一 channel metadata projection，让 `reduceThreads` 成为唯一 thread 回放 reducer。
