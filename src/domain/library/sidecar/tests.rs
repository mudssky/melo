use std::path::PathBuf;

use camino::Utf8PathBuf;
use tempfile::tempdir;

use super::*;
use crate::core::config::settings::Settings;
use crate::core::db::bootstrap::DatabaseBootstrap;
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::MetadataReader;

fn fixture_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3")
}

/// 生成 1x1 合法 PNG 字节，供封面上传与内嵌测试使用。
fn tiny_png_bytes() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([64, 128, 240, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("encode tiny png");
    buf.into_inner()
}

async fn setup_library(temp: &tempfile::TempDir, read_only: bool) -> (Settings, LibraryService) {
    let db_path = temp.path().join("melo.db");
    let mut settings = Settings::default();
    settings.database.path = Utf8PathBuf::from_path_buf(db_path).unwrap();
    settings.library.read_only = read_only;
    DatabaseBootstrap::new(&settings).init().await.unwrap();
    let library = LibraryService::with_lofty(settings.clone());
    (settings, library)
}

#[tokio::test]
async fn save_song_assets_supports_sidecar_and_readonly_overlay_fallback() {
    let temp = tempdir().unwrap();
    let music_dir = temp.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("夜航星.mp3");
    std::fs::copy(fixture_mp3(), &song_path).unwrap();

    // 1. 可写曲库：保存逐字 TTML 歌词与单曲同名 PNG 封面为旁置 Sidecar
    let (_settings, library) = setup_library(&temp, false).await;
    let song_id = library.ensure_song_id_for_path(&song_path).await.unwrap();
    let png = tiny_png_bytes();
    let png_b64 = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&png)
    );
    let ttml = "<tt><body><div><p begin=\"00:01.000\"><span>夜航星</span></p></div></body></tt>";

    let saved = save_song_assets(
        &library,
        song_id,
        SaveSongAssetsInput {
            target: AssetSaveTarget::Sidecar,
            allow_overlay_fallback: true,
            lyrics: Some(ttml.to_string()),
            lyrics_format: Some("ttml".to_string()),
            cover_base64: Some(png_b64.clone()),
            cover_mime: None,
            cover_scope: SaveCoverScope::Track,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(saved.storage_mode, "sidecar");
    assert!(!saved.used_overlay_fallback);
    assert!(music_dir.join("夜航星.ttml").is_file());
    assert!(music_dir.join("夜航星.png").is_file());

    // 验证 /lyrics 完整透传 raw TTML，供前端逐字动效引擎直接解析
    let lyrics_view = library.song_lyrics(song_id).await.unwrap();
    assert_eq!(lyrics_view.lyrics_source_kind, "sidecar");
    assert_eq!(lyrics_view.lyrics_format.as_deref(), Some("ttml"));
    assert_eq!(lyrics_view.raw.as_deref(), Some(ttml));

    let art = library
        .artwork_for_song(song_id)
        .await
        .unwrap()
        .expect("artwork ref");
    assert_eq!(art.source_kind, "sidecar");

    // 2. 只读曲库：Embedded 必须 403 拦截；Sidecar 自动回退至本地 Overlay 且零修改原目录
    let ro_temp = tempdir().unwrap();
    let ro_music = ro_temp.path().join("ro_music");
    std::fs::create_dir_all(&ro_music).unwrap();
    let ro_song = ro_music.join("晴天.mp3");
    std::fs::copy(fixture_mp3(), &ro_song).unwrap();
    let before_bytes = std::fs::read(&ro_song).unwrap();

    let (_ro_settings, ro_library) = setup_library(&ro_temp, true).await;
    let ro_id = ro_library.ensure_song_id_for_path(&ro_song).await.unwrap();

    let embed_err = save_song_assets(
        &ro_library,
        ro_id,
        SaveSongAssetsInput {
            target: AssetSaveTarget::Embedded,
            lyrics: Some("[00:01.00]禁止写回".to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(embed_err, MeloError::LibraryReadOnly));

    let overlay_saved = save_song_assets(
        &ro_library,
        ro_id,
        SaveSongAssetsInput {
            target: AssetSaveTarget::Sidecar,
            allow_overlay_fallback: true,
            lyrics: Some("[00:01.00]只读覆盖层歌词".to_string()),
            cover_base64: Some(png_b64),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(overlay_saved.storage_mode, "overlay");
    assert!(overlay_saved.used_overlay_fallback);
    // 原只读曲库目录内绝无新增旁置文件，原音频字节一字未改
    assert!(!ro_music.join("晴天.lrc").exists());
    assert!(!ro_music.join("晴天.png").exists());
    assert_eq!(std::fs::read(&ro_song).unwrap(), before_bytes);

    // 常规重新索引后仍应保留本地覆盖层歌词与封面
    ro_library.ensure_song_id_for_path(&ro_song).await.unwrap();
    let ro_lyrics = ro_library.song_lyrics(ro_id).await.unwrap();
    assert_eq!(ro_lyrics.lyrics_source_kind, "overlay");
    assert_eq!(ro_lyrics.raw.as_deref(), Some("[00:01.00]只读覆盖层歌词"));
    let ro_art = ro_library
        .artwork_bytes_for_song(ro_id, "full")
        .await
        .unwrap()
        .expect("overlay cover bytes");
    assert_eq!(ro_art.mime, "image/png");
}

#[tokio::test]
async fn scan_and_pack_sidecars_embeds_atomically_and_respects_readonly() {
    let temp = tempdir().unwrap();
    let music_dir = temp.path().join("album");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("Track01.mp3");
    std::fs::copy(fixture_mp3(), &song_path).unwrap();
    let lrc_path = music_dir.join("Track01.qrc");
    let cover_path = music_dir.join("Track01.png");
    let qrc_text = "[1000,3000]故(1000,500)事(1500,500)";
    std::fs::write(&lrc_path, qrc_text).unwrap();
    std::fs::write(&cover_path, tiny_png_bytes()).unwrap();

    // 1. 只读模式下预览可见候选，但打包会安全跳过且不改原音频
    let (_ro_settings, ro_library) = setup_library(&temp, true).await;
    let song_id = ro_library
        .ensure_song_id_for_path(&song_path)
        .await
        .unwrap();
    let preview = scan_sidecar_pack_candidates(&ro_library, None, None)
        .await
        .unwrap();
    assert_eq!(preview.candidate_count, 1);
    assert_eq!(preview.read_only_count, 1);
    assert_eq!(preview.items[0].lyrics_format.as_deref(), Some("qrc"));
    assert_eq!(preview.items[0].cover_scope.as_deref(), Some("track"));

    let ro_pack = pack_sidecars_into_audio(
        &ro_library,
        PackSidecarsInput {
            song_ids: Some(vec![song_id]),
            overwrite_embedded: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(ro_pack.packed_songs, 0);
    assert_eq!(ro_pack.skipped_read_only, 1);

    // 2. 可写模式下执行一键打包内嵌（保留原 sidecar），验证 lofty 回读包含歌词与封面
    let mut rw_settings = ro_library.settings().clone();
    rw_settings.library.read_only = false;
    let rw_library = LibraryService::with_lofty(rw_settings);

    let pack_res = pack_sidecars_into_audio(
        &rw_library,
        PackSidecarsInput {
            song_ids: Some(vec![song_id]),
            pack_lyrics: true,
            pack_cover: true,
            overwrite_embedded: true,
            after_pack: SidecarAfterPackAction::Keep,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(pack_res.packed_songs, 1);
    assert_eq!(pack_res.embedded_lyrics_count, 1);
    assert_eq!(pack_res.embedded_cover_count, 1);
    assert_eq!(pack_res.trashed_files, 0);
    assert!(lrc_path.is_file());
    assert!(cover_path.is_file());

    let embedded = LoftyMetadataReader.read(&song_path).unwrap();
    assert_eq!(embedded.lyrics.as_deref(), Some(qrc_text));
    assert!(embedded.embedded_artwork.is_some());
}

#[tokio::test]
async fn independent_asset_strategies_follow_mode_and_dry_run_pack() {
    let temp = tempdir().unwrap();
    let music_dir = temp.path().join("music");
    std::fs::create_dir_all(&music_dir).unwrap();
    let song_path = music_dir.join("星海.mp3");
    std::fs::copy(fixture_mp3(), &song_path).unwrap();

    let (_settings, library) = setup_library(&temp, false).await;
    let song_id = library.ensure_song_id_for_path(&song_path).await.unwrap();

    let png = tiny_png_bytes();
    let png_b64 = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&png)
    );

    // 1. 封面走 embedded，歌词走 sidecar：同一次请求各自独立落盘
    let mixed = save_song_assets(
        &library,
        song_id,
        SaveSongAssetsInput {
            target: AssetSaveTarget::Sidecar,
            cover_target: Some(AssetSaveTarget::Embedded),
            lyrics_target: Some(AssetSaveTarget::Sidecar),
            allow_overlay_fallback: true,
            lyrics: Some("[00:01.00]外置歌词初版".to_string()),
            lyrics_format: Some("lrc".to_string()),
            cover_base64: Some(png_b64.clone()),
            cover_mime: None,
            cover_scope: SaveCoverScope::Track,
        },
    )
    .await
    .unwrap();
    assert_eq!(mixed.storage_mode, "mixed");
    assert_eq!(mixed.cover_storage_mode.as_deref(), Some("embedded"));
    assert_eq!(mixed.lyrics_storage_mode.as_deref(), Some("sidecar"));
    assert!(music_dir.join("星海.lrc").is_file());
    assert!(!music_dir.join("星海.png").exists());

    // 2. Follow 智能跟随：当前封面是 embedded -> 写回 embedded；当前歌词是 sidecar -> 更新外置 .lrc
    let followed = save_song_assets(
        &library,
        song_id,
        SaveSongAssetsInput {
            target: AssetSaveTarget::Follow,
            cover_target: Some(AssetSaveTarget::Follow),
            lyrics_target: Some(AssetSaveTarget::Follow),
            allow_overlay_fallback: true,
            lyrics: Some("[00:02.00]智能跟随更新外置歌词".to_string()),
            lyrics_format: Some("lrc".to_string()),
            cover_base64: Some(png_b64.clone()),
            cover_mime: None,
            cover_scope: SaveCoverScope::Track,
        },
    )
    .await
    .unwrap();
    assert_eq!(followed.cover_storage_mode.as_deref(), Some("embedded"));
    assert_eq!(followed.lyrics_storage_mode.as_deref(), Some("sidecar"));
    assert_eq!(
        std::fs::read_to_string(music_dir.join("星海.lrc")).unwrap(),
        "[00:02.00]智能跟随更新外置歌词"
    );

    // 3. 只读曲库下 Follow 安全回落至本地覆盖层，原文件字节不变
    let mut ro_settings = library.settings().clone();
    ro_settings.library.read_only = true;
    let ro_library = LibraryService::with_lofty(ro_settings);
    let before_bytes = std::fs::read(&song_path).unwrap();
    let ro_followed = save_song_assets(
        &ro_library,
        song_id,
        SaveSongAssetsInput {
            target: AssetSaveTarget::Follow,
            cover_target: Some(AssetSaveTarget::Follow),
            lyrics_target: Some(AssetSaveTarget::Follow),
            allow_overlay_fallback: true,
            lyrics: Some("[00:03.00]只读跟随回落覆盖层".to_string()),
            lyrics_format: Some("lrc".to_string()),
            cover_base64: Some(png_b64),
            cover_mime: None,
            cover_scope: SaveCoverScope::Track,
        },
    )
    .await
    .unwrap();
    assert_eq!(ro_followed.storage_mode, "overlay");
    assert!(ro_followed.used_overlay_fallback);
    assert_eq!(std::fs::read(&song_path).unwrap(), before_bytes);

    // 4. dry_run 模式打包预览不修改磁盘音频也不移动旁置文件
    let dry = pack_sidecars_into_audio(
        &library,
        PackSidecarsInput {
            song_ids: Some(vec![song_id]),
            pack_lyrics: true,
            pack_cover: false,
            overwrite_embedded: true,
            after_pack: SidecarAfterPackAction::Trash,
            dry_run: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(dry.dry_run);
    assert_eq!(dry.packed_songs, 1);
    assert_eq!(dry.items[0].status, "would_pack");
    assert_eq!(dry.trashed_files, 1);
    assert!(music_dir.join("星海.lrc").is_file());
    assert_eq!(std::fs::read(&song_path).unwrap(), before_bytes);
}
