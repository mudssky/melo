# 代码复用思考指南

> **目的**：写新代码前先停一下 —— 它是不是已经存在了？

---

## 问题

**重复代码是不一致 bug 的头号来源。**

当你复制粘贴或重写已有逻辑时：

- 修 bug 传不出去
- 行为随时间分叉
- 代码库更难理解

---

## 写新代码之前

### 步骤 1：先搜索

```bash
# 搜相似函数名
grep -r "functionName" .

# 搜相似逻辑关键词
grep -r "keyword" .
```

### 步骤 2：问这些问题

| 问题 | 如果是…… |
|------|----------|
| 是否已有相似函数？ | 使用或扩展它 |
| 该模式是否在别处用过？ | 跟随现有模式 |
| 能否做成共享 utility？ | 放到正确位置再创建 |
| 是否在从另一文件抄代码？ | **停** —— 先抽到共享层 |

---

## 常见重复模式

### 模式 1：复制粘贴函数

**坏**：把校验函数复制到另一个文件

**好**：抽到共享 utilities，需要处 import

### 模式 2：相似组件

**坏**：新建一个与现有组件 80% 相似的组件

**好**：用 props/variants 扩展现有组件

### 模式 3：重复常量

**坏**：同一常量在多个文件各定义一次

**好**：单一真相源，到处 import

### 模式 4：重复抽取 payload 字段

**坏**：多个消费者各自 cast 同一 JSON/event 字段：

```typescript
const description = (ev as { description?: string }).description;
const context = (ev as { context?: ContextEntry[] }).context;
```

哪怕只有两行，也是重复的契约逻辑。每个消费者都有自己的「合法 payload」定义。

**好**：把 decoder / type guard / projection 放在数据所有者旁边：

```typescript
if (isThreadEvent(ev)) {
  renderThreadEvent(ev);
}
```

**规则**：同一未类型化 payload 字段在 2+ 处被读取时，在加第三个读取点前先做共享 type guard / normalizer / projection。

---

## 何时抽象

**应当抽象**：

- 同一代码出现 3 次以上
- 逻辑复杂到容易藏 bug
- 可能被多人需要

**不要抽象**：

- 只用一次
- 平凡 one-liner
- 抽象比重复更复杂

---

## 批量修改之后

当你对多个文件做了相似改动：

1. **复查**：是否抓全了实例？
2. **搜索**：再 grep 是否有漏网
3. **考虑**：是否应该抽象？

### Reducer 应使用穷尽结构

当状态由 action 类值（`action`、`kind`、`status`、`phase`）派生时，优先一个 `switch` 的 reducer，而不是散落的 `if/else`。

```typescript
// 坏：按 action 分叉的状态迁移难审计
if (action === "opened") { ... }
else if (action === "comment") { ... }
else if (action === "status") { ... }

// 好：一个 reducer 拥有迁移表
switch (event.action) {
  case "opened":
    ...
    return;
  case "comment":
    ...
    return;
}
```

当 event log 是真相源时尤其重要。Reducer 是文档化的回放模型；展示代码和命令不应复制其中片段。

---

## 提交前检查清单

- [ ] 已搜索现有相似代码
- [ ] 没有本应共享却被复制粘贴的逻辑
- [ ] 没有在共享 decoder 之外重复读未类型化 payload 字段
- [ ] 常量只在一处定义
- [ ] 相似模式结构一致
- [ ] Reducer/action 迁移集中在一个 reducer 或 command dispatcher

---

## 陷阱：Python if/elif/else 无穷尽检查

**问题**：Python 的 if/elif/else 没有编译期穷尽检查。给 `Literal` 类型（如 `Platform`）加新值时，现有链可能静默落到 `else` 并返回错误默认。

**症状**：新 platform 部分可用 —— 某些方法返回 Claude 默认而不是平台值，且不报错。

**示例**（`cli_adapter.py`）：

```python
# 坏："gemini" 落到 else，返回 "claude"
@property
def cli_name(self) -> str:
    if self.platform == "opencode":
        return "opencode"
    else:
        return "claude"  # gemini 静默拿到 "claude"！

# 好：每个 platform 显式分支
@property
def cli_name(self) -> str:
    if self.platform == "opencode":
        return "opencode"
    elif self.platform == "gemini":
        return "gemini"
    else:
        return "claude"
```

**预防**：给 Python `Literal` 加新值时，搜索所有按该类型分支的 if/elif/else，补显式分支。不要假设 `else` 对新值仍然正确。

---

## 陷阱：不对称机制产出相同文件集

**问题**：两种机制必须产出同一文件集时（例如 init 用递归目录复制，update 用手动 `files.set()`），结构变更（重命名、移动、加子目录）只会走自动机制；手动机制会静默漂移。

**症状**：init 完美，update 却写错路径或漏文件。

**预防**：

- **最好**：消灭不对称 —— 让手动路径调用自动路径（例如 `collectTemplateFiles()` 调用 `getAllScripts()`，而不是维护自己的列表）
- **若不可避免**：加回归测试比较两种机制输出
- 迁移目录结构时，搜索所有引用旧结构的代码路径

**真实例子**：`trellis update` 曾为 11 个脚本维护手动 `files.set()` 列表，而 `getAllScripts()` 已跟踪它们。修复：用 `for..of getAllScripts()` 替换手动列表。见 v0.4.0-beta.3 的 `update.ts` 重构。

---

## 模板文件注册（Trellis 专用）

向 `src/templates/trellis/scripts/` 加新文件时：

**单一注册点**：`src/templates/trellis/index.ts`

1. 增加 `export const xxxScript = readTemplate("scripts/path/file.py");`
2. 加入 `getAllScripts()` Map

即可。`commands/update.ts` 直接用 `getAllScripts()` —— 无需手动同步。

**为何重要**：不进 `getAllScripts()`，`trellis update` 就不会把文件同步到用户项目，修 bug 和功能传不出去。

**历史**：v0.4.0-beta.3 之前，`update.ts` 有手维护文件列表，经常与 `getAllScripts()` 脱节，导致 11 个 Python 文件在 `trellis update` 时被静默跳过。修复是删除重复列表，以 `getAllScripts()` 为唯一真相源。

### 新脚本速查

```bash
# 新增 .py 后，确认已在 getAllScripts()：
grep -l "newFileName" src/templates/trellis/index.ts  # 应能匹配
```

### 模板同步约定

`.trellis/scripts/`（本仓 dogfood）与 `packages/cli/src/templates/trellis/scripts/`（模板）必须保持一致。改完 `.trellis/scripts/` 后务必同步：

```bash
rsync -av --delete --exclude='__pycache__' .trellis/scripts/ packages/cli/src/templates/trellis/scripts/
```

**陷阱**：rsync 源/目标写反会造出嵌套垃圾目录（如 `.trellis/scripts/packages/cli/...`）。运行前务必核对路径。
