# WebUI 歌单与队列管理 — 设计

## 状态
可在 start 前继续细化；伞形 design 已定栈与目录约定。

## 要点
- 归属 `web/src/features/...` 见伞形 design  
- API 契约以 OpenAPI 为准  
- 依赖：硬依赖 scaffold；软依赖 library（加歌）

## 待决（start 前关闭）
1. 路由库（react-router）版本  
2. 服务端状态库选型  
3. UI 组件：轻量自研 vs 小组件库（保持 KISS）
