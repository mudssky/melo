use sea_orm::ActiveValue::Set;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, QueryOrder};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::db::connection::connect;
use crate::core::db::entities::{playlist_entries, playlists, share_links};
use crate::core::error::{MeloError, MeloResult};

/// 分享范围类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareScopeKind {
    /// 全库只读。
    Library,
    /// 单歌单只读。
    Playlist,
}

impl ShareScopeKind {
    /// 稳定字符串。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `&'static str`
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Library => "library",
            Self::Playlist => "playlist",
        }
    }

    /// 从配置/请求解析。
    ///
    /// # 参数
    /// - `raw`：输入
    ///
    /// # 返回值
    /// - `Option<Self>`
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "library" | "library_read" => Some(Self::Library),
            "playlist" => Some(Self::Playlist),
            _ => None,
        }
    }
}

/// 创建分享请求。
#[derive(Debug, Clone)]
pub struct CreateShareInput {
    /// 范围。
    pub scope: ShareScopeKind,
    /// playlist 名（playlist scope 必填）。
    pub scope_ref: Option<String>,
    /// 有效小时数（≥1）。
    pub ttl_hours: u32,
    /// 可选标签。
    pub label: Option<String>,
}

/// 对外列表/详情（无明文 token）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareRecord {
    /// 公开 id。
    pub id: String,
    /// 范围 kind。
    pub scope_kind: String,
    /// 范围引用。
    pub scope_ref: Option<String>,
    /// 过期时间。
    pub expires_at: String,
    /// 撤销时间。
    pub revoked_at: Option<String>,
    /// 创建时间。
    pub created_at: String,
    /// 标签。
    pub label: Option<String>,
    /// 使用次数。
    pub use_count: i64,
}

/// 鉴权命中的 share 主体（含 scope）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareTokenLookup {
    /// 公开 id。
    pub id: String,
    /// 范围。
    pub scope: ShareScopeKind,
    /// playlist 名。
    pub scope_ref: Option<String>,
}

/// 分享链接领域服务。
#[derive(Clone)]
pub struct ShareService {
    settings: Settings,
}

impl ShareService {
    /// 构造服务。
    ///
    /// # 参数
    /// - `settings`：全局配置
    ///
    /// # 返回值
    /// - `Self`
    pub fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// 创建分享：返回记录 + **仅此一次**的明文 token。
    ///
    /// # 参数
    /// - `input`：创建参数
    ///
    /// # 返回值
    /// - `MeloResult<(ShareRecord, String)>`：记录与明文 token
    pub async fn create(&self, input: CreateShareInput) -> MeloResult<(ShareRecord, String)> {
        if input.ttl_hours == 0 {
            return Err(MeloError::Message("share_ttl_hours_invalid".to_string()));
        }
        let scope_ref = match input.scope {
            ShareScopeKind::Library => None,
            ShareScopeKind::Playlist => {
                let name = input
                    .scope_ref
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| MeloError::Message("share_playlist_required".to_string()))?
                    .to_string();
                Some(name)
            }
        };

        let id = Uuid::new_v4().to_string();
        // 256 bit 量级明文：两个 uuid 拼接
        let token = format!(
            "{}{}",
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple()
        );
        let token_hash = hash_token(&token);
        let now = OffsetDateTime::now_utc();
        let expires = now + time::Duration::hours(i64::from(input.ttl_hours));
        let created_at = now.format(&Rfc3339).map_err(|e| MeloError::Message(e.to_string()))?;
        let expires_at = expires
            .format(&Rfc3339)
            .map_err(|e| MeloError::Message(e.to_string()))?;

        let connection = connect(&self.settings).await?;
        share_links::ActiveModel {
            id: Set(id.clone()),
            token_hash: Set(token_hash),
            scope_kind: Set(input.scope.as_str().to_string()),
            scope_ref: Set(scope_ref.clone()),
            expires_at: Set(expires_at.clone()),
            revoked_at: Set(None),
            created_at: Set(created_at.clone()),
            label: Set(input.label.clone()),
            use_count: Set(0),
        }
        .insert(&connection)
        .await
        .map_err(|e| MeloError::Message(e.to_string()))?;

        tracing::info!(share_id = %id, scope = input.scope.as_str(), "share_link_created");

        Ok((
            ShareRecord {
                id,
                scope_kind: input.scope.as_str().to_string(),
                scope_ref,
                expires_at,
                revoked_at: None,
                created_at,
                label: input.label,
                use_count: 0,
            },
            token,
        ))
    }

    /// 列出全部分享（无明文）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `MeloResult<Vec<ShareRecord>>`
    pub async fn list(&self) -> MeloResult<Vec<ShareRecord>> {
        let connection = connect(&self.settings).await?;
        let rows = share_links::Entity::find()
            .order_by_desc(share_links::Column::CreatedAt)
            .all(&connection)
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?;
        Ok(rows.into_iter().map(model_to_record).collect())
    }

    /// 撤销分享。
    ///
    /// # 参数
    /// - `id`：公开 id
    ///
    /// # 返回值
    /// - `MeloResult<bool>`：是否找到并撤销
    pub async fn revoke(&self, id: &str) -> MeloResult<bool> {
        let connection = connect(&self.settings).await?;
        let Some(model) = share_links::Entity::find_by_id(id.to_string())
            .one(&connection)
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?
        else {
            return Ok(false);
        };
        if model.revoked_at.is_some() {
            return Ok(true);
        }
        let now = OffsetDateTime::now_utc()
            .format(&Rfc3339)
            .map_err(|e| MeloError::Message(e.to_string()))?;
        let mut active: share_links::ActiveModel = model.into();
        active.revoked_at = Set(Some(now));
        active
            .update(&connection)
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?;
        tracing::info!(share_id = %id, "share_link_revoked");
        Ok(true)
    }

    /// 用明文 token 查找有效分享（未撤销且未过期）。
    ///
    /// # 参数
    /// - `token`：明文 token
    ///
    /// # 返回值
    /// - `MeloResult<Option<ShareTokenLookup>>`
    pub async fn find_valid_by_token(&self, token: &str) -> MeloResult<Option<ShareTokenLookup>> {
        let token = token.trim();
        if token.is_empty() {
            return Ok(None);
        }
        let hash = hash_token(token);
        let connection = connect(&self.settings).await?;
        let Some(model) = share_links::Entity::find()
            .filter(share_links::Column::TokenHash.eq(hash))
            .one(&connection)
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?
        else {
            return Ok(None);
        };
        if model.revoked_at.is_some() {
            return Ok(None);
        }
        let expires = OffsetDateTime::parse(&model.expires_at, &Rfc3339)
            .map_err(|e| MeloError::Message(e.to_string()))?;
        if OffsetDateTime::now_utc() >= expires {
            return Ok(None);
        }
        let scope = ShareScopeKind::parse(&model.scope_kind)
            .ok_or_else(|| MeloError::Message("share_scope_corrupt".to_string()))?;

        // 尽力递增 use_count（失败不阻断鉴权）
        let mut active: share_links::ActiveModel = model.clone().into();
        active.use_count = Set(model.use_count.saturating_add(1));
        let _ = active.update(&connection).await;

        Ok(Some(ShareTokenLookup {
            id: model.id,
            scope,
            scope_ref: model.scope_ref,
        }))
    }

    /// 判断 song 是否属于分享的 playlist scope。
    ///
    /// # 参数
    /// - `playlist_name`：歌单名
    /// - `song_id`：歌曲 id
    ///
    /// # 返回值
    /// - `MeloResult<bool>`
    pub async fn playlist_contains_song(
        &self,
        playlist_name: &str,
        song_id: i64,
    ) -> MeloResult<bool> {
        let connection = connect(&self.settings).await?;
        let Some(playlist) = playlists::Entity::find()
            .filter(playlists::Column::Name.eq(playlist_name))
            .one(&connection)
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?
        else {
            return Ok(false);
        };
        let entry = playlist_entries::Entity::find()
            .filter(playlist_entries::Column::PlaylistId.eq(playlist.id))
            .filter(playlist_entries::Column::SongId.eq(song_id))
            .one(&connection)
            .await
            .map_err(|e| MeloError::Message(e.to_string()))?;
        Ok(entry.is_some())
    }
}

/// SHA-256 hex。
///
/// # 参数
/// - `token`：明文
///
/// # 返回值
/// - `String`：小写 hex
pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// 实体转记录。
///
/// # 参数
/// - `model`：行
///
/// # 返回值
/// - `ShareRecord`
fn model_to_record(model: share_links::Model) -> ShareRecord {
    ShareRecord {
        id: model.id,
        scope_kind: model.scope_kind,
        scope_ref: model.scope_ref,
        expires_at: model.expires_at,
        revoked_at: model.revoked_at,
        created_at: model.created_at,
        label: model.label,
        use_count: model.use_count,
    }
}

#[cfg(test)]
mod tests;

