use std::io::{Cursor, Write};

use camino::Utf8PathBuf;
use tempfile::TempDir;

use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::domain::fonts::{
    FontRepository, MAX_CUSTOM_FONT_BYTES, detect_and_validate_font, extract_font_payload,
    normalize_font_display_name, validate_preference_namespace,
};
use crate::domain::storage::BlobStore;

async fn setup_repo() -> (TempDir, BlobStore, FontRepository) {
    let dir = TempDir::new().expect("temp dir");
    let mut settings = Settings::default();
    settings.database.path = Utf8PathBuf::from_path_buf(dir.path().join("melo.db")).unwrap();
    DatabaseBootstrap::new(&settings)
        .prepare_runtime_database()
        .await
        .expect("migrate db");
    let blobs = BlobStore::from_settings(&settings);
    let repo = FontRepository::new(settings, blobs.clone());
    (dir, blobs, repo)
}

#[test]
fn detects_valid_font_magic_bytes_and_rejects_invalid_payloads() {
    let woff2 = detect_and_validate_font(b"wOF2\x00\x01\x00\x00test").expect("woff2");
    assert_eq!(woff2.format, "woff2");
    assert_eq!(woff2.mime, "font/woff2");

    let ttf = detect_and_validate_font(b"\x00\x01\x00\x00ttf-body").expect("ttf");
    assert_eq!(ttf.format, "ttf");
    assert_eq!(ttf.mime, "font/ttf");

    let otf = detect_and_validate_font(b"OTTOotf-body").expect("otf");
    assert_eq!(otf.format, "otf");
    assert_eq!(otf.mime, "font/otf");

    assert!(detect_and_validate_font(b"").is_err());
    assert!(detect_and_validate_font(b"<html>not a font</html>").is_err());

    let oversized = vec![b'w', b'O', b'F', b'2']
        .into_iter()
        .chain(std::iter::repeat_n(0u8, MAX_CUSTOM_FONT_BYTES))
        .collect::<Vec<_>>();
    assert!(detect_and_validate_font(&oversized).is_err());
}

#[test]
fn normalizes_font_names_and_validates_preference_namespaces() {
    assert_eq!(
        normalize_font_display_name(None, Some("LXGWWenKai-Regular.woff2"), "fallback"),
        "LXGWWenKai-Regular"
    );
    assert_eq!(
        normalize_font_display_name(Some("  手写楷体  "), Some("a.ttf"), "fallback"),
        "手写楷体"
    );
    assert_eq!(
        validate_preference_namespace("player_skin").expect("valid ns"),
        "player_skin"
    );
    assert!(validate_preference_namespace("Bad Space!").is_err());
    assert!(validate_preference_namespace("").is_err());
}

#[tokio::test]
async fn upload_list_read_delete_custom_font_and_protect_from_blob_gc() {
    let (_dir, blobs, repo) = setup_repo().await;
    let payload = b"wOF2\x00\x01\x00\x00sample-custom-font-bytes";

    let saved = repo
        .upload_font(Some("霞鹜手写"), Some("demo.woff2"), payload)
        .await
        .expect("upload font");
    assert_eq!(saved.name, "霞鹜手写");
    assert_eq!(saved.format, "woff2");
    assert_eq!(saved.size_bytes, payload.len() as u64);

    // 重复上传同内容应幂等复用已有记录
    let dup = repo
        .upload_font(Some("重复名"), Some("demo2.woff2"), payload)
        .await
        .expect("dedup upload");
    assert_eq!(dup.id, saved.id);

    // 孤儿 GC 不应误删仍被引用的自定义字体 Blob
    let gc_before = blobs.gc_orphan_blobs().await.expect("gc before delete");
    assert_eq!(gc_before.deleted_blobs, 0);

    // 读取字体字节成功
    let (meta, blob, bytes) = repo
        .read_font_file(saved.id)
        .await
        .expect("read font")
        .expect("font exists");
    assert_eq!(meta.id, saved.id);
    assert_eq!(blob.mime, "font/woff2");
    assert_eq!(bytes, payload);

    // 列表包含已上传字体与内置 3 款开源目录
    let list = repo.list_fonts().await.expect("list fonts");
    assert_eq!(list.fonts.len(), 1);
    assert_eq!(list.catalog.len(), 3);

    // 删除字体记录后，孤儿 GC 可安全回收底层 Blob
    assert!(repo.delete_font(saved.id).await.expect("delete font"));
    let gc_after = blobs.gc_orphan_blobs().await.expect("gc after delete");
    assert_eq!(gc_after.deleted_blobs, 1);
}

#[tokio::test]
async fn user_preferences_upsert_and_read_roundtrip() {
    let (_dir, _blobs, repo) = setup_repo().await;
    assert!(
        repo.get_user_preference("player_skin")
            .await
            .expect("get empty")
            .is_none()
    );

    let payload = serde_json::json!({
        "skinId": "lyric-cinema",
        "globalLyricsFontFamily": "LXGW WenKai",
        "globalLyricsFontWeight": 500
    });
    let saved = repo
        .upsert_user_preference("player_skin", payload.clone())
        .await
        .expect("upsert pref");
    assert_eq!(saved.namespace, "player_skin");
    assert_eq!(saved.payload, payload);

    let loaded = repo
        .get_user_preference("player_skin")
        .await
        .expect("get saved")
        .expect("exists");
    assert_eq!(loaded.payload, payload);
}

#[test]
fn extracts_preferred_woff2_font_from_zip_release_archive() {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer.start_file("README.txt", opts).unwrap();
        writer.write_all(b"license info").unwrap();
        writer.start_file("SmileySans-Oblique.ttf", opts).unwrap();
        writer.write_all(b"\x00\x01\x00\x00ttf-fallback").unwrap();
        writer
            .start_file("SmileySans-Oblique.ttf.woff2", opts)
            .unwrap();
        writer.write_all(b"wOF2preferred-woff2-body").unwrap();
        writer.finish().unwrap();
    }

    let zip_bytes = cursor.into_inner();
    let extracted =
        extract_font_payload(&zip_bytes, Some("SmileySans-Oblique.ttf.woff2")).expect("extract");
    assert_eq!(extracted, b"wOF2preferred-woff2-body");
    assert_eq!(
        detect_and_validate_font(&extracted).expect("valid").format,
        "woff2"
    );

    // 未指定文件名时自动优先 .woff2
    let auto_pick = extract_font_payload(&zip_bytes, None).expect("auto pick");
    assert_eq!(auto_pick, b"wOF2preferred-woff2-body");
}
