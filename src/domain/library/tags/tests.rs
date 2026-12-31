use std::collections::BTreeMap;
use std::path::PathBuf;

use tempfile::tempdir;

use super::*;
use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::MetadataReader;
use crate::domain::library::repository::LibraryRepository;

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3")
}

#[test]
fn normalize_tag_and_custom_field_key_handles_hierarchy_and_validation() {
    assert_eq!(
        normalize_tag_name("  #OST \\ Anime  ").unwrap(),
        ("OST/Anime".to_string(), "ost/anime".to_string())
    );
    assert!(normalize_tag_name(" / / ").is_err());
    assert_eq!(
        normalize_custom_field_key("  SeriesName_1 ").unwrap(),
        "seriesname_1"
    );
    assert!(normalize_custom_field_key("bad key!").is_err());
}

#[tokio::test]
async fn tag_dictionary_hierarchy_query_merge_custom_fields_modify_and_embed_roundtrip() {
    let dir = tempdir().unwrap();
    let music_dir = dir.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();

    let song1_path = music_dir.join("ost_track.mp3");
    let song2_path = music_dir.join("inst.mp3");
    std::fs::copy(fixture_mp3(), &song1_path).unwrap();
    std::fs::copy(fixture_mp3(), &song2_path).unwrap();

    let mut settings = Settings::for_test(dir.path().join("melo.db"));
    settings.library.read_only = false;
    DatabaseBootstrap::new(&settings).init().await.unwrap();

    let repo = LibraryRepository::new(settings.clone());
    // 先把根目录设为只读，用于校验 embed 被拒
    let root = repo
        .upsert_library_root(
            &music_dir.to_string_lossy(),
            Some("Main"),
            true,
            true,
            false,
        )
        .await
        .unwrap();

    let mut meta1 = LoftyMetadataReader.read(&song1_path).unwrap();
    meta1.title = "Sample Track".to_string();
    meta1.artist = Some("Sample Artist".to_string());
    meta1.bpm = Some(158);
    meta1.language = Some("jp".to_string());
    meta1.grouping = Some("OST/Anime".to_string());

    let mut meta2 = LoftyMetadataReader.read(&song2_path).unwrap();
    meta2.title = "Sample Instrumental (Off Vocal)".to_string();
    meta2.artist = Some("Sample Artist 2".to_string());
    meta2.bpm = Some(235);
    meta2.language = Some("inst".to_string());
    meta2.grouping = Some("Instrumental".to_string());

    let id1 = repo
        .upsert_song(&song1_path, &meta1, None, None)
        .await
        .unwrap();
    let id2 = repo
        .upsert_song(&song2_path, &meta2, None, None)
        .await
        .unwrap();

    // 1. 创建与分配层级标签 & 自定义字段
    set_song_tags(
        &settings,
        id1,
        &[
            "OST/Anime".to_string(),
            "语言/日语".to_string(),
            "ost_alias".to_string(),
        ],
    )
    .await
    .unwrap();
    set_song_tags(
        &settings,
        id2,
        &["语言/日语".to_string(), "形式/伴奏".to_string()],
    )
    .await
    .unwrap();

    let mut f1 = BTreeMap::new();
    f1.insert("series".to_string(), "Original".to_string());
    f1.insert("data_source".to_string(), "musicbrainz".to_string());
    set_song_custom_fields(&settings, id1, &f1).await.unwrap();

    // 2. 层级前缀查询：tag:OST 应命中 OST/Anime；-tag:形式/伴奏 应排除 song2
    let q_ost = query_songs_enriched(
        &settings,
        "tag:OST bpm>=140",
        TrackSortBy::Bpm,
        SortOrder::Desc,
        50,
        0,
    )
    .await
    .unwrap();
    assert_eq!(q_ost.total, 1);
    assert_eq!(q_ost.items[0].id, id1);
    assert_eq!(q_ost.average_bpm, Some(158));

    let q_jp_no_inst = query_songs_enriched(
        &settings,
        "tag:语言/日语 -tag:形式",
        TrackSortBy::Default,
        SortOrder::Asc,
        50,
        0,
    )
    .await
    .unwrap();
    assert_eq!(q_jp_no_inst.total, 1);
    assert_eq!(q_jp_no_inst.items[0].id, id1);

    let q_field = query_songs_enriched(
        &settings,
        "field.series:original",
        TrackSortBy::Default,
        SortOrder::Asc,
        50,
        0,
    )
    .await
    .unwrap();
    assert_eq!(q_field.total, 1);
    assert_eq!(q_field.items[0].id, id1);

    // 3. 搜索与合并同义标签
    let alias_id = find_tag_id_by_name(&settings, "ost_alias")
        .await
        .unwrap()
        .unwrap();
    let target_tag = create_tag(
        &settings,
        &CreateTagRequest {
            name: "OST/Game".to_string(),
            color: Some("#2563eb".to_string()),
            description: None,
        },
    )
    .await
    .unwrap();
    let merged = merge_tags(
        &settings,
        &MergeTagsRequest {
            source_tag_id: alias_id,
            target_tag_id: target_tag.id,
        },
    )
    .await
    .unwrap();
    assert_eq!(merged.affected_songs, 1);
    assert!(
        find_tag_id_by_name(&settings, "ost_alias")
            .await
            .unwrap()
            .is_none()
    );

    // 4. 自动发现自定义字段键
    let keys = list_custom_field_keys(&settings).await.unwrap();
    assert!(
        keys.iter()
            .any(|k| k.key == "series" && k.top_values == vec!["Original"])
    );

    // 5. 只读保护下 embed 被拒；解锁后批量 modify (--apply --embed) 写回音频并用 LoftyMetadataReader 回读验证
    let ro_err = embed_song_all_to_audio(&settings, id1).await.unwrap_err();
    assert!(matches!(ro_err, MeloError::LibraryReadOnly));

    repo.update_library_root(root.id, None, None, Some(false), None)
        .await
        .unwrap();

    let mut set_std = BTreeMap::new();
    set_std.insert("composer".to_string(), "Sample Composer".to_string());
    let mut set_cf = BTreeMap::new();
    set_cf.insert("era".to_string(), "2020s".to_string());

    // dry-run 不修改 DB
    let preview = modify_library_songs(
        &settings,
        &ModifySongsRequest {
            query: Some("field.series:Original".to_string()),
            song_ids: None,
            set_fields: set_std.clone(),
            add_tags: vec!["情绪/高燃".to_string()],
            remove_tags: vec!["OST/Game".to_string()],
            set_custom_fields: set_cf.clone(),
            unset_custom_fields: vec![],
            embed: true,
            dry_run: true,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(preview.matched_songs, 1);
    assert_eq!(preview.changed_songs, 1);
    assert_eq!(preview.embedded_songs, 0);

    // 真实执行 + 原子嵌入音频
    let applied = modify_library_songs(
        &settings,
        &ModifySongsRequest {
            query: Some("field.series:Original".to_string()),
            song_ids: None,
            set_fields: set_std,
            add_tags: vec!["情绪/高燃".to_string()],
            remove_tags: vec!["OST/Game".to_string()],
            set_custom_fields: set_cf,
            unset_custom_fields: vec![],
            embed: true,
            dry_run: false,
            limit: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(applied.changed_songs, 1);
    assert_eq!(applied.embedded_songs, 1);
    assert_eq!(applied.failed_songs, 0);

    // 回读磁盘音频本体，确认标准扩展字段 + 自定义标签 + 自定义 KV 字段全部成功嵌入！
    let reread = LoftyMetadataReader.read(&song1_path).unwrap();
    assert_eq!(reread.composer.as_deref(), Some("Sample Composer"));
    assert_eq!(reread.grouping.as_deref(), Some("OST/Anime"));
    assert_eq!(reread.bpm, Some(158));
    assert!(reread.embedded_tags.contains(&"情绪/高燃".to_string()));
    assert!(reread.embedded_tags.contains(&"OST/Anime".to_string()));
    assert_eq!(
        reread
            .embedded_custom_fields
            .get("series")
            .map(String::as_str),
        Some("Original")
    );
    assert_eq!(
        reread.embedded_custom_fields.get("era").map(String::as_str),
        Some("2020s")
    );
}
