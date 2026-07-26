# 实施：服务发现

## 依赖

| 项 | 说明 |
|---|---|
| 文档链 | `docs/deploy-remote.md`（remote-deploy 任务） |
| 代码可选 | 无硬依赖；mDNS flag 独立 |

## 步骤

1. **文档（必做）**  
   - 扩写 `docs/deploy-remote.md` 增加「主机名与发现」节 **或** 新 `docs/service-discovery.md`  
   - 链 roadmap-remote  
   - 明确：发现后仍要 token  

2. **评估记录**  
   - 在本 implement 或 design 保留「二期 mDNS 库候选」一句（已写 design）  

3. **可选 mDNS 实现**（时间盒，超时则仅文档过验收）  
   - settings flag  
   - 启动时 spawn 广告任务；关闭时 unregister  
   - 手动：`dns-sd -B` / Avahi 浏览  

4. **Web 帮助链**  
   - ConnectionForm hint 链接  

5. **验证**  
   - 文档审阅清单  
   - flag off 无行为变化（测或 diff）

## 文件列表

| 路径 | 动作 |
|---|---|
| `docs/service-discovery.md` 或 `docs/deploy-remote.md` | 必做 |
| `docs/roadmap-remote-multi-device.md` | 链接 |
| `src/core/config/settings.rs` | 可选 mdns |
| `src/daemon/discovery.rs` | 可选 |
| `apps/web/.../ConnectionForm.tsx` | 帮助链 |
| `config.example.toml` | 可选注释 |

## 验证

```bash
# 文档：按步骤在局域网用主机名打开 Web（人工）
# 若 mdns：
# dns-sd -B _http._tcp  # 或项目选定类型
cargo test -p melo -- discovery  # 若有
```

## 完成定义

- [ ] 文档可跟做且含 auth 警告  
- [ ] 默认无 mDNS 时零行为变化  
- [ ] 若做 mDNS：无 token 进 TXT；flag 可关  
- [ ] relatedFiles 更新  

## 优先级裁剪

若排期紧：**只交文档即标完成**（与 design 一期一致），mDNS 代码进 notes follow-up。
