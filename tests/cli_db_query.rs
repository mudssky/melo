use assert_cmd::Command;
use predicates::prelude::*;
use std::path::Path;
use tempfile::tempdir;

/// 把路径写成 TOML 双引号字符串可用的形式。
///
/// # 参数
/// - `path`：原始路径
///
/// # 返回值
/// - `String`：TOML 友好路径
fn path_for_toml(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// 写入最小配置并初始化数据库。
///
/// # 参数
/// - `temp`：临时目录
///
/// # 返回值
/// - `(config_path, db_path)`
fn prepare_config(temp: &tempfile::TempDir) -> (std::path::PathBuf, std::path::PathBuf) {
    let config_path = temp.path().join("config.toml");
    let db_path = temp.path().join("melo.db");
    std::fs::write(
        &config_path,
        format!(
            r#"
[database]
path = "{}"
"#,
            path_for_toml(&db_path)
        ),
    )
    .unwrap();

    let mut init = Command::cargo_bin("melo").unwrap();
    init.env("MELO_CONFIG_PATH", &config_path);
    init.args(["db", "init"]);
    init.assert()
        .success()
        .stdout(predicate::str::contains("ok"));

    (config_path, db_path)
}

/// 构造最小 beets fixture，字段与 scripts/tests 对齐。
///
/// # 参数
/// - `path`：输出 beets.db 路径
///
/// # 返回值
/// - 无
async fn write_beets_fixture(path: &Path) {
    let pool = melo::core::db::connection::connect_path(path)
        .await
        .unwrap();
    for stmt in [
        "CREATE TABLE albums (id INTEGER PRIMARY KEY, album TEXT, year INTEGER, artpath TEXT)",
        "CREATE TABLE items (
            id INTEGER PRIMARY KEY,
            path TEXT,
            album_id INTEGER,
            title TEXT,
            artist TEXT,
            album TEXT,
            track INTEGER,
            disc INTEGER,
            length REAL,
            genre TEXT,
            lyrics TEXT,
            format TEXT,
            bitrate INTEGER,
            samplerate INTEGER,
            bitdepth INTEGER,
            channels INTEGER
        )",
        "INSERT INTO albums (id, album, year, artpath) VALUES (1, 'Brave Shine', 2015, 'D:/covers/cover.jpg')",
        "INSERT INTO items (id, path, album_id, title, artist, album, track, disc, length, genre, lyrics, format, bitrate, samplerate, bitdepth, channels)
         VALUES (1, 'D:/Music/brave-shine.flac', 1, 'Brave Shine', 'Aimer', 'Brave Shine', 1, 1, 212.0, 'J-Pop', 'fly high', 'FLAC', 900000, 48000, 24, 2)",
    ] {
        sqlx::query(stmt).execute(&pool).await.unwrap();
    }
    pool.close().await;
}

#[test]
fn db_query_rejects_destructive_sql() {
    let temp = tempdir().unwrap();
    let (config_path, _) = prepare_config(&temp);

    for sql in [
        "DELETE FROM songs",
        "DROP TABLE songs",
        "INSERT INTO songs (title) VALUES ('x')",
        "SELECT 1; DROP TABLE songs",
    ] {
        let mut cmd = Command::cargo_bin("melo").unwrap();
        cmd.env("MELO_CONFIG_PATH", &config_path);
        cmd.args(["db", "query", sql]);
        cmd.assert()
            .failure()
            .stderr(predicate::str::contains("SELECT").or(predicate::str::contains("invalid")));
    }
}

#[tokio::test]
async fn db_query_returns_rows_and_respects_limit() {
    let temp = tempdir().unwrap();
    let (config_path, db_path) = prepare_config(&temp);

    let pool = melo::core::db::connection::connect_path(&db_path)
        .await
        .unwrap();
    let artist_id = sqlx::query(
        "INSERT INTO artists (name, sort_name, search_name, created_at, updated_at) VALUES ('Aimer', 'Aimer', 'aimer', '1', '1')",
    )
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let album_id = sqlx::query(
        "INSERT INTO albums (title, album_artist_id, year, source_dir, created_at, updated_at) VALUES ('Brave Shine', ?, 2015, NULL, '1', '1')",
    )
    .bind(artist_id)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    for title in ["Alpha", "Beta", "Gamma"] {
        sqlx::query(
            "INSERT INTO songs (path, title, artist_id, album_id, track_no, disc_no, duration_seconds, genre, lyrics, lyrics_source_kind, lyrics_source_path, lyrics_format, lyrics_updated_at, format, bitrate, sample_rate, bit_depth, channels, file_size, file_mtime, added_at, scanned_at, updated_at)
             VALUES (?, ?, ?, ?, 1, 1, 180.0, NULL, NULL, 'none', NULL, NULL, NULL, 'flac', NULL, NULL, NULL, NULL, 0, 0, '1', '1', '1')",
        )
        .bind(format!("/tmp/{title}.flac"))
        .bind(title)
        .bind(artist_id)
        .bind(album_id)
        .execute(&pool)
        .await
        .unwrap();
    }
    pool.close().await;

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.args([
        "db",
        "query",
        "SELECT title FROM songs ORDER BY title",
        "--limit",
        "2",
    ]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("\"count\": 2"))
        .stdout(predicate::str::contains("\"truncated\": true"))
        .stdout(predicate::str::contains("Alpha"))
        .stdout(predicate::str::contains("Beta"))
        .stdout(predicate::str::contains("\"ok\": true"));
}

#[tokio::test]
async fn db_import_beets_dry_run_prints_plan_without_writing() {
    let temp = tempdir().unwrap();
    let (config_path, db_path) = prepare_config(&temp);
    let beets_db = temp.path().join("beets.db");
    write_beets_fixture(&beets_db).await;

    // dry-run 前先记下目标库 size，确认不写入。
    let before = std::fs::metadata(&db_path).unwrap();

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.args([
        "db",
        "import-beets",
        "--src",
        beets_db.to_str().unwrap(),
        "--dry-run",
    ]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("\"dry_run\": true"))
        .stdout(predicate::str::contains("beets.db"))
        .stdout(predicate::str::contains("melo.db"));

    let after = std::fs::metadata(&db_path).unwrap();
    assert_eq!(before.len(), after.len());
}

#[tokio::test]
async fn db_import_beets_runs_script_and_imports_song() {
    let temp = tempdir().unwrap();
    let (config_path, db_path) = prepare_config(&temp);
    let beets_db = temp.path().join("beets.db");
    write_beets_fixture(&beets_db).await;

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.args(["db", "import-beets", "--src", beets_db.to_str().unwrap()]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("\"ok\": true"))
        .stdout(predicate::str::contains("\"dry_run\": false"));

    let pool = melo::core::db::connection::connect_path(&db_path)
        .await
        .unwrap();
    let song: (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT title, lyrics, format FROM songs WHERE title = 'Brave Shine'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(song.0, "Brave Shine");
    assert_eq!(song.1.as_deref(), Some("fly high"));
    assert_eq!(song.2.as_deref(), Some("FLAC"));

    let album: (String, Option<i64>) =
        sqlx::query_as("SELECT title, year FROM albums WHERE title = 'Brave Shine'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(album.0, "Brave Shine");
    assert_eq!(album.1, Some(2015));
}

#[test]
fn db_import_beets_missing_src_returns_clear_error() {
    let temp = tempdir().unwrap();
    let (config_path, _) = prepare_config(&temp);
    let missing = temp.path().join("missing-beets.db");

    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env("MELO_CONFIG_PATH", &config_path);
    cmd.args(["db", "import-beets", "--src", missing.to_str().unwrap()]);
    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("beets database not found"));
}

#[test]
fn db_help_lists_query_and_import_beets() {
    let mut cmd = Command::cargo_bin("melo").unwrap();
    cmd.env_remove("LC_ALL")
        .env("LANG", "en_US.UTF-8")
        .args(["db", "--help"]);
    cmd.assert()
        .success()
        .stdout(predicate::str::contains("query"))
        .stdout(predicate::str::contains("import-beets"))
        .stdout(predicate::str::contains("melo db query"));
}
