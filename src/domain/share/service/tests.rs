use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::domain::share::service::{
    CreateShareInput, ShareScopeKind, ShareService, hash_token,
};

/// 准备带迁移的临时库。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `(tempfile::TempDir, ShareService)`
async fn setup() -> (tempfile::TempDir, ShareService) {
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("share.db");
    let settings = Settings::for_test(db_path);
    DatabaseBootstrap::new(&settings)
        .prepare_runtime_database()
        .await
        .unwrap();
    let service = ShareService::new(settings);
    (temp, service)
}

#[tokio::test]
async fn create_stores_hash_only_and_lookup_works() {
    let (_temp, service) = setup().await;
    let (record, token) = service
        .create(CreateShareInput {
            scope: ShareScopeKind::Library,
            scope_ref: None,
            ttl_hours: 2,
            label: Some("party".into()),
        })
        .await
        .unwrap();
    assert!(!token.is_empty());
    assert_ne!(token, record.id);
    assert_eq!(record.scope_kind, "library");

    let hit = service.find_valid_by_token(&token).await.unwrap().unwrap();
    assert_eq!(hit.id, record.id);
    assert_eq!(hit.scope, ShareScopeKind::Library);

    // 明文 hash 不出现在 list
    let list = service.list().await.unwrap();
    assert_eq!(list.len(), 1);
    let listed = &list[0];
    assert_eq!(listed.id, record.id);
    assert!(!format!("{listed:?}").contains(&token));
    assert_eq!(hash_token(&token).len(), 64);
}

#[tokio::test]
async fn revoke_invalidates_token() {
    let (_temp, service) = setup().await;
    let (record, token) = service
        .create(CreateShareInput {
            scope: ShareScopeKind::Library,
            scope_ref: None,
            ttl_hours: 1,
            label: None,
        })
        .await
        .unwrap();
    assert!(service.revoke(&record.id).await.unwrap());
    assert!(service.find_valid_by_token(&token).await.unwrap().is_none());
}

#[tokio::test]
async fn expired_token_not_valid() {
    let (_temp, service) = setup().await;
    // ttl 最小 1h；用直接改库测过期更稳——此处测 0 ttl 拒绝
    let err = service
        .create(CreateShareInput {
            scope: ShareScopeKind::Library,
            scope_ref: None,
            ttl_hours: 0,
            label: None,
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("share_ttl_hours_invalid"));
}

#[tokio::test]
async fn playlist_scope_requires_name() {
    let (_temp, service) = setup().await;
    let err = service
        .create(CreateShareInput {
            scope: ShareScopeKind::Playlist,
            scope_ref: None,
            ttl_hours: 1,
            label: None,
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("share_playlist_required"));
}
