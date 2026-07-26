# 只读分享链接

> 任务 `07-26-share-link-readonly`。依赖 daemon-auth + guest 权限表。  
> **公网分享必须 HTTPS**（反代 TLS，见 `docs/deploy-remote.md`）。

## 能力

- 主人（admin）创建限时只读 token：全库 `library` 或单歌单 `playlist`
- 好友用 Bearer（或 `?token=`）访问；能力 ⊆ **listener**，再加 scope 收紧
- **不能** scan / organize / 改歌单 / 关机 / 管理分享
- 可撤销；过期或撤销后 **401**
- DB **只存 SHA-256 hash**；明文 token **仅创建响应返回一次**

## API

```bash
# 创建（admin）
curl -sS -X POST "$BASE/api/shares" \
  -H "Authorization: Bearer $MELO_API_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"scope":"library","ttl_hours":48,"label":"weekend"}'
# → data: { id, token, url_hint, expires_at, ... }

# 列表（无明文）
curl -sS -H "Authorization: Bearer $MELO_API_TOKEN" "$BASE/api/shares"

# 撤销
curl -sS -X DELETE -H "Authorization: Bearer $MELO_API_TOKEN" "$BASE/api/shares/<id>"

# 访客使用
curl -sS -H "Authorization: Bearer <share-token>" "$BASE/api/library/songs"
curl -sS -H "Authorization: Bearer <share-token>" -X POST "$BASE/api/library/scan" \
  -H "Content-Type: application/json" -d '{"path":"/x"}'
# → 403 code=1403
```

推荐把 token 放在 URL **fragment**（`#token=`）避免进 access log；Web 只读壳可后置，一期 API 足够。

## 安全

- 日志只记 `share_id` / scope，**不记明文 token**
- 高熵 token（双 uuid ≈ 256 bit 文本）
- 与长期 `listener_token` 独立：分享可撤销/过期
