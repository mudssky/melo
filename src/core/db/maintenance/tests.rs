use tempfile::tempdir;

use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::core::db::connection::connect_readonly;
use crate::core::db::maintenance::{backup, checkpoint_wal};

#[tokio::test]
async fn backup_creates_consistent_sqlite_snapshot_and_overwrites_existing_target() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    let dest = dir.path().join("backups").join("melo-hot.db");
    backup(&db_path, &dest).await.unwrap();
    assert!(dest.is_file());

    // 二次覆盖同一目标路径也应通过原子替换成功。
    backup(&db_path, &dest).await.unwrap();

    let pool = connect_readonly(&dest).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM library_roots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn checkpoint_wal_succeeds_for_initialized_database() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("melo.db");
    let settings = Settings::for_test(db_path.clone());
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    checkpoint_wal(&db_path).await.unwrap();
}
