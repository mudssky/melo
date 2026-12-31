use std::path::{Path, PathBuf};

use axum::Router;
use axum::http::header;
use axum::routing::get;
use tempfile::TempDir;

use super::contracts::{
    LyricsSearchRequest, MetadataScrapeRequest, PlaylistImportRequest, PluginTrack,
    ScrobbleEventKind, ScrobbleRequest, StreamResolveRequest, TrackSearchRequest,
};
use super::error::PluginError;
use super::http_bridge::{HttpBridgePolicy, PluginHttpBridge};
use super::importer::{ImportPluginTrackRequest, PluginMediaManager};
use super::manifest::{PluginCapability, PluginManifest};
use super::registry::PluginRegistry;
use super::runtime::{LoadedPlugin, SandboxBudget};
use crate::core::config::settings::Settings;
use crate::domain::library::lofty_reader::LoftyMetadataReader;
use crate::domain::library::metadata::MetadataReader;
use crate::domain::library::service::LibraryService;

/// 写入单个测试插件目录（`manifest.json` + `index.js`）。
fn write_plugin_dir(root: &Path, folder: &str, manifest_json: &str, js: &str) -> PathBuf {
    let dir = root.join(folder);
    std::fs::create_dir_all(&dir).expect("create plugin dir");
    std::fs::write(dir.join("manifest.json"), manifest_json).expect("write manifest");
    std::fs::write(dir.join("index.js"), js).expect("write entry js");
    dir
}

/// 生成一个 1x1 像素的最小合法 PNG 字节（供封面下载与 `lofty` 内嵌校验）。
fn tiny_png_bytes() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([24, 160, 251, 255]));
    let mut cursor = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .expect("encode png");
    cursor.into_inner()
}

#[test]
fn manifest_rejects_traversal_and_wildcard_all_domains() {
    let traversal = r#"{
        "id": "bad-entry",
        "name": "Bad Entry",
        "entry": "../secret.js",
        "capabilities": ["source"]
    }"#;
    assert!(matches!(
        PluginManifest::parse(traversal),
        Err(PluginError::Manifest(_))
    ));

    let wildcard_all = r#"{
        "id": "bad-domain",
        "name": "Bad Domain",
        "capabilities": ["source"],
        "permissions": { "domains": ["*"] }
    }"#;
    assert!(matches!(
        PluginManifest::parse(wildcard_all),
        Err(PluginError::Permission(_))
    ));

    let valid = PluginManifest::parse(
        r#"{
            "id": "good-plugin",
            "name": "Good Plugin",
            "capabilities": ["source", "lyrics"],
            "permissions": { "domains": ["api.example.com", "*.cdn.example.org"] }
        }"#,
    )
    .expect("valid manifest");
    assert!(valid.is_domain_allowed("api.example.com"));
    assert!(valid.is_domain_allowed("audio.cdn.example.org"));
    assert!(!valid.is_domain_allowed("cdn.example.org"));
    assert!(!valid.is_domain_allowed("evil.com"));
}

#[test]
fn http_bridge_blocks_unlisted_domains_non_http_and_private_ips() {
    let manifest = PluginManifest::parse(
        r#"{
            "id": "net-test",
            "name": "Net Test",
            "capabilities": ["source"],
            "permissions": { "domains": ["api.example.com", "127.0.0.1", "localhost"] }
        }"#,
    )
    .expect("manifest");
    let bridge = PluginHttpBridge::new(manifest, HttpBridgePolicy::default()).expect("bridge");

    assert!(
        bridge
            .validate_url("https://api.example.com/v1/tracks")
            .is_ok()
    );
    assert!(matches!(
        bridge.validate_url("https://other.example.com/v1"),
        Err(PluginError::Permission(_))
    ));
    assert!(matches!(
        bridge.validate_url("file:///etc/passwd"),
        Err(PluginError::Permission(_))
    ));
    // 即使在白名单内，默认生产策略也会拦截回环/私网 SSRF
    assert!(matches!(
        bridge.validate_url("http://127.0.0.1:8080/internal"),
        Err(PluginError::Permission(_))
    ));
    assert!(matches!(
        bridge.validate_url("http://localhost:8080/internal"),
        Err(PluginError::Permission(_))
    ));
}

#[tokio::test]
async fn example_demo_provider_runs_all_five_extension_points() {
    let examples_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
    let registry = PluginRegistry::load_from_dirs(
        &[examples_dir],
        SandboxBudget::default(),
        HttpBridgePolicy::default(),
    );
    assert_eq!(
        registry.load_report().loaded,
        vec!["demo-provider", "mock-scraper"]
    );
    assert!(registry.load_report().failed.is_empty());

    let summary = registry.list_plugins();
    assert_eq!(summary.len(), 2);
    let demo = summary
        .iter()
        .find(|p| p.id == "demo-provider")
        .expect("demo-provider summary");
    assert_eq!(demo.capabilities.len(), 5);

    let search = registry
        .search_tracks(
            Some("demo-provider"),
            &TrackSearchRequest {
                query: "Nocturne".to_string(),
                ..Default::default()
            },
        )
        .await
        .expect("search_tracks");
    assert_eq!(search.tracks.len(), 1);
    assert_eq!(search.tracks[0].plugin_id.as_deref(), Some("demo-provider"));

    let stream = registry
        .resolve_stream(
            "demo-provider",
            &StreamResolveRequest {
                track_id: "demo-track-1".to_string(),
                preferred_quality: Some("lossless".to_string()),
            },
        )
        .await
        .expect("resolve_stream");
    assert_eq!(stream.format, "flac");
    assert!(stream.url.starts_with("https://demo.melo.invalid/"));

    let lyrics = registry
        .search_lyrics(
            None,
            &LyricsSearchRequest {
                title: "Nocturne".to_string(),
                ..Default::default()
            },
        )
        .await
        .expect("search_lyrics");
    assert!(
        lyrics.candidates[0]
            .synced_lyrics
            .as_deref()
            .unwrap_or_default()
            .contains("[00:00.00]")
    );

    let meta = registry
        .scrape_metadata(
            None,
            &MetadataScrapeRequest {
                title: "Nocturne".to_string(),
                ..Default::default()
            },
        )
        .await
        .expect("scrape_metadata");
    assert_eq!(meta.candidates[0].year, Some(2026));

    let scrobbles = registry
        .scrobble(
            None,
            &ScrobbleRequest {
                event: ScrobbleEventKind::Scrobble,
                title: "Nocturne".to_string(),
                artist: "Melo Demo Ensemble".to_string(),
                album: Some("Demo Sessions".to_string()),
                duration_seconds: Some(185.0),
                played_at_unix: 1_760_000_000,
            },
        )
        .await
        .expect("scrobble");
    assert_eq!(scrobbles.len(), 1);
    assert!(scrobbles[0].accepted);

    let imported = registry
        .import_playlist(
            "demo-provider",
            &PlaylistImportRequest {
                url_or_id: "pl-001".to_string(),
            },
        )
        .await
        .expect("import_playlist");
    assert_eq!(imported.tracks.len(), 1);
}

#[tokio::test]
async fn sandbox_enforces_timeout_memory_limit_and_no_fs_access() {
    let manifest = PluginManifest {
        id: "hostile-test".to_string(),
        name: "Hostile Test".to_string(),
        version: "0.1.0".to_string(),
        description: String::new(),
        author: String::new(),
        homepage: None,
        repository: None,
        min_melo_version: None,
        entry: "index.js".to_string(),
        capabilities: vec![PluginCapability::Source],
        permissions: Default::default(),
        config_schema: Vec::new(),
        cache: Default::default(),
    };

    // 1. 死循环超时中断
    let loop_plugin = LoadedPlugin::new(
        manifest.clone(),
        "globalThis.meloPlugin = { searchTracks() { while (true) {} } };".to_string(),
        HttpBridgePolicy::default(),
    )
    .expect("loop plugin");
    let err = loop_plugin
        .invoke::<_, serde_json::Value>(
            "searchTracks",
            &TrackSearchRequest {
                query: "x".to_string(),
                ..Default::default()
            },
            SandboxBudget {
                max_memory_bytes: 8 * 1024 * 1024,
                max_stack_bytes: 256 * 1024,
                timeout_ms: 80,
            },
        )
        .await
        .expect_err("infinite loop must time out");
    assert!(matches!(err, PluginError::Timeout(_)), "got: {err:?}");

    // 2. 内存超限保护
    let oom_plugin = LoadedPlugin::new(
        manifest.clone(),
        "globalThis.meloPlugin = { searchTracks() { const a = []; while (true) { a.push(new Array(100000).fill('x')); } } };"
            .to_string(),
        HttpBridgePolicy::default(),
    )
    .expect("oom plugin");
    let oom_err = oom_plugin
        .invoke::<_, serde_json::Value>(
            "searchTracks",
            &TrackSearchRequest {
                query: "x".to_string(),
                ..Default::default()
            },
            SandboxBudget {
                max_memory_bytes: 2 * 1024 * 1024,
                max_stack_bytes: 256 * 1024,
                timeout_ms: 2_000,
            },
        )
        .await
        .expect_err("oom must be caught cleanly");
    assert!(
        matches!(oom_err, PluginError::Execution(_) | PluginError::Timeout(_)),
        "got: {oom_err:?}"
    );

    // 3. 沙盒中无文件系统 / Node 进程 API
    let probe_plugin = LoadedPlugin::new(
        manifest,
        r#"module.exports = {
            async searchTracks() {
                return {
                    hasRequire: typeof require !== 'undefined',
                    hasProcess: typeof process !== 'undefined',
                    hasFs: typeof Deno !== 'undefined' || typeof Bun !== 'undefined'
                };
            }
        };"#
        .to_string(),
        HttpBridgePolicy::default(),
    )
    .expect("probe plugin");
    let probe: serde_json::Value = probe_plugin
        .invoke(
            "searchTracks",
            &TrackSearchRequest::default(),
            SandboxBudget::default(),
        )
        .await
        .expect("probe ok");
    assert_eq!(probe["hasRequire"], serde_json::json!(false));
    assert_eq!(probe["hasProcess"], serde_json::json!(false));
    assert_eq!(probe["hasFs"], serde_json::json!(false));
}

#[tokio::test]
async fn http_bridge_stream_cache_and_one_click_import_with_embedded_tags_work_end_to_end() {
    let fixture_mp3 = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/full_test.mp3"),
    )
    .expect("read mp3 fixture");
    let cover_png = tiny_png_bytes();

    let mp3_for_route = fixture_mp3.clone();
    let png_for_route = cover_png.clone();
    let app = Router::new()
        .route(
            "/api/search",
            get(|| async {
                axum::Json(serde_json::json!({
                    "items": [{
                        "id": "track-42",
                        "title": "Starlight Echo",
                        "artist": "Melo Studio",
                        "album": "v2 Anthology"
                    }]
                }))
            }),
        )
        .route(
            "/media/track-42.mp3",
            get(move || {
                let bytes = mp3_for_route.clone();
                async move { ([(header::CONTENT_TYPE, "audio/mpeg")], bytes) }
            }),
        )
        .route(
            "/media/cover.png",
            get(move || {
                let bytes = png_for_route.clone();
                async move { ([(header::CONTENT_TYPE, "image/png")], bytes) }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock server");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{addr}");
    let server_handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let tmp = TempDir::new().expect("tempdir");
    let plugins_root = tmp.path().join("plugins");
    let manifest_json = r#"{
        "id": "local-mock",
        "name": "Local Mock Source",
        "capabilities": ["source", "lyrics", "metadata"],
        "permissions": { "domains": ["127.0.0.1"] }
    }"#;
    let plugin_js = format!(
        r#"
        const BASE = "{base_url}";
        globalThis.meloPlugin = {{
            async searchTracks(req) {{
                const resp = await melo.http.fetch(BASE + "/api/search");
                const data = JSON.parse(resp.body);
                return {{
                    tracks: data.items.map(item => ({{
                        id: item.id,
                        title: item.title,
                        artist: item.artist,
                        album: item.album,
                        cover_url: BASE + "/media/cover.png"
                    }}))
                }};
            }},
            async resolveStream(req) {{
                return {{
                    url: BASE + "/media/" + req.track_id + ".mp3",
                    format: "mp3",
                    bitrate_kbps: 320,
                    quality: "320k"
                }};
            }},
            async searchLyrics(req) {{
                return {{
                    candidates: [{{
                        synced_lyrics: "[00:00.00]" + req.title + "\n[00:03.50]Embedded via rquickjs + lofty"
                    }}]
                }};
            }},
            async scrapeMetadata(req) {{
                return {{
                    candidates: [{{
                        title: req.title,
                        artist: "Melo Studio",
                        album: "v2 Anthology",
                        genre: "Electronic",
                        track_number: 3,
                        cover_url: BASE + "/media/cover.png"
                    }}]
                }};
            }}
        }};
        "#
    );
    write_plugin_dir(&plugins_root, "local-mock", manifest_json, &plugin_js);

    // 顺手测试未授权域名会被 melo.http.fetch 直接拒绝
    write_plugin_dir(
        &plugins_root,
        "evil-net",
        r#"{
            "id": "evil-net",
            "name": "Evil Net",
            "capabilities": ["source"],
            "permissions": { "domains": ["allowed.example.com"] }
        }"#,
        &format!(
            r#"globalThis.meloPlugin = {{
                async searchTracks() {{
                    await melo.http.fetch("{base_url}/api/search");
                    return {{ tracks: [] }};
                }}
            }};"#
        ),
    );

    let registry = PluginRegistry::load_from_dirs(
        &[plugins_root],
        SandboxBudget::default(),
        HttpBridgePolicy::allow_loopback_for_tests(),
    );
    assert_eq!(registry.load_report().loaded.len(), 2);

    // 越权域名被拦截
    let denied = registry
        .search_tracks(
            Some("evil-net"),
            &TrackSearchRequest {
                query: "any".to_string(),
                ..Default::default()
            },
        )
        .await
        .expect_err("unlisted domain must be blocked");
    assert!(
        matches!(denied, PluginError::Permission(_)),
        "got: {denied:?}"
    );

    // 合法白名单请求通过
    let searched = registry
        .search_tracks(
            Some("local-mock"),
            &TrackSearchRequest {
                query: "Starlight".to_string(),
                ..Default::default()
            },
        )
        .await
        .expect("allowed search");
    assert_eq!(searched.tracks.len(), 1);
    let track: PluginTrack = searched.tracks[0].clone();

    let mut settings = Settings::for_test(tmp.path().join("melo.db"));
    crate::core::db::bootstrap::DatabaseBootstrap::new(&settings)
        .init()
        .await
        .expect("init test database");
    settings.plugins.stream_cache_dir = tmp
        .path()
        .join("stream-cache")
        .to_string_lossy()
        .into_owned();
    settings.plugins.import_target_dir = Some(
        tmp.path()
            .join("music-library")
            .to_string_lossy()
            .into_owned(),
    );

    let manager = PluginMediaManager::new(registry.clone(), settings.clone());

    // 1. 边播边缓存：首次下载 + 二次命中缓存
    let first_cache = manager
        .cache_stream(
            "local-mock",
            &StreamResolveRequest {
                track_id: track.id.clone(),
                preferred_quality: Some("320k".to_string()),
            },
        )
        .await
        .expect("first cache download");
    assert!(!first_cache.cache_hit);
    assert!(Path::new(&first_cache.cached_path).is_file());

    let second_cache = manager
        .cache_stream(
            "local-mock",
            &StreamResolveRequest {
                track_id: track.id.clone(),
                preferred_quality: Some("320k".to_string()),
            },
        )
        .await
        .expect("second cache hit");
    assert!(second_cache.cache_hit);
    assert_eq!(first_cache.cached_path, second_cache.cached_path);

    // 2. 全局 read_only 开启时拒绝一键入库写文件
    let mut ro_settings = settings.clone();
    ro_settings.library.read_only = true;
    let ro_manager = PluginMediaManager::new(registry.clone(), ro_settings.clone());
    let library = LibraryService::with_lofty(settings.clone());
    let ro_err = ro_manager
        .import_to_library(
            &ImportPluginTrackRequest {
                plugin_id: "local-mock".to_string(),
                track: track.clone(),
                preferred_quality: Some("highest".to_string()),
                metadata_plugin_id: Some("local-mock".to_string()),
                lyrics_plugin_id: Some("local-mock".to_string()),
                target_dir: None,
            },
            &library,
        )
        .await
        .expect_err("read_only must block import");
    assert!(matches!(ro_err, PluginError::Permission(_)));

    // 单目录只读同样不能通过插件导入绕过；拒绝必须早于创建目录。
    let blocked = tmp.path().join("music-library/blocked");
    library
        .repository()
        .upsert_library_root(blocked.to_str().unwrap(), None, true, true, false)
        .await
        .unwrap();
    let err = manager
        .import_to_library(
            &ImportPluginTrackRequest {
                plugin_id: "local-mock".to_string(),
                track: track.clone(),
                preferred_quality: None,
                metadata_plugin_id: None,
                lyrics_plugin_id: None,
                target_dir: Some("blocked".into()),
            },
            &library,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, PluginError::Permission(_)));
    assert!(!blocked.exists());

    // 3. 正式一键收入本地曲库：下载 + lofty 原子内嵌标签/封面/LRC + 扫描入库
    let imported = manager
        .import_to_library(
            &ImportPluginTrackRequest {
                plugin_id: "local-mock".to_string(),
                track,
                preferred_quality: Some("highest".to_string()),
                metadata_plugin_id: Some("local-mock".to_string()),
                lyrics_plugin_id: Some("local-mock".to_string()),
                target_dir: None,
            },
            &library,
        )
        .await
        .expect("one-click import to library");

    assert!(imported.embedded_lyrics);
    assert!(imported.embedded_cover);
    assert_eq!(imported.song.title, "Starlight Echo");
    assert_eq!(imported.song.artist.as_deref(), Some("Melo Studio"));

    // 使用 LoftyMetadataReader 直接回读落盘音频文件本体，验证"音频文件即真源"
    let reread = LoftyMetadataReader
        .read(Path::new(&imported.file_path))
        .expect("reread embedded metadata");
    assert_eq!(reread.title, "Starlight Echo");
    assert_eq!(reread.artist.as_deref(), Some("Melo Studio"));
    assert_eq!(reread.album.as_deref(), Some("v2 Anthology"));
    assert_eq!(reread.genre.as_deref(), Some("Electronic"));
    assert_eq!(reread.track_no, Some(3));
    assert!(reread.embedded_artwork.is_some());
    assert!(
        reread
            .lyrics
            .as_deref()
            .unwrap_or_default()
            .contains("[00:03.50]Embedded via rquickjs + lofty")
    );

    server_handle.abort();
}

#[test]
fn public_resolver_checks_mapped_addresses_and_special_networks() {
    use super::http_bridge::is_public_destination;
    for addr in [
        "10.0.0.2",
        "100.64.0.1",
        "169.254.1.1",
        "224.0.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "fc00::1",
        "fe80::1",
        "2001:db8::5",
        "64:ff9b::a00:1",
    ] {
        assert!(!is_public_destination(addr.parse().unwrap()), "{addr}");
    }
    for addr in ["8.8.8.8", "2606:4700:4700::1111"] {
        assert!(is_public_destination(addr.parse().unwrap()));
    }
}

#[tokio::test]
async fn import_is_confined_and_existing_files_are_never_overwritten() {
    use super::importer::{checked_directory, commit_import, import_target};
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("imports");
    assert!(import_target(&root, Some("../outside")).is_err());
    assert!(import_target(&root, Some(tmp.path().to_str().unwrap())).is_err());
    let album = checked_directory(&root, &import_target(&root, Some("artist/album")).unwrap())
        .await
        .unwrap();
    let original = album.join("same.mp3");
    std::fs::write(&original, b"original").unwrap();
    let staging = tempfile::NamedTempFile::new_in(&album)
        .unwrap()
        .into_temp_path();
    let next = commit_import(staging, &album, "same", "mp3").unwrap();
    assert_ne!(next, original);
    assert_eq!(std::fs::read(&original).unwrap(), b"original");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(tmp.path(), root.join("link")).unwrap();
        assert!(
            checked_directory(&root, &root.join("link/escape"))
                .await
                .is_err()
        );
        assert!(!tmp.path().join("escape").exists());
    }
}

#[tokio::test]
async fn stream_quota_never_deletes_unmanaged_files() {
    let tmp = TempDir::new().unwrap();
    let unrelated = tmp.path().join("track.mp3");
    let ours = tmp.path().join("abcdefabcdefabcdefabcdefabcdefab.mp3");
    std::fs::write(&unrelated, b"library").unwrap();
    std::fs::write(&ours, b"cache").unwrap();
    super::importer::trim_stream_cache(tmp.path(), 2 * 1024 * 1024 * 1024)
        .await
        .unwrap();
    assert!(!ours.exists());
    assert!(unrelated.exists());
}

#[cfg(unix)]
#[test]
fn plugin_entry_cannot_follow_outside_link() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("plugins");
    let dir = write_plugin_dir(
        &root,
        "linked",
        r#"{"id":"linked","name":"linked","entry":"other.js"}"#,
        "",
    );
    let outside = tmp.path().join("outside.js");
    std::fs::write(&outside, "globalThis.meloPlugin = {};").unwrap();
    std::os::unix::fs::symlink(outside, dir.join("other.js")).unwrap();
    let registry = PluginRegistry::load_from_dirs(
        &[root],
        SandboxBudget::default(),
        HttpBridgePolicy::default(),
    );
    assert!(registry.load_report().loaded.is_empty());
    assert_eq!(registry.load_report().failed.len(), 1);
}

#[test]
fn fake_ip_proxy_option_only_allows_rfc2544_range_not_private_or_loopback() {
    use super::http_bridge::is_public_destination_with_options;
    let fake_ip: std::net::IpAddr = "198.18.7.242".parse().unwrap();
    let loopback: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let lan: std::net::IpAddr = "192.168.1.10".parse().unwrap();

    assert!(!is_public_destination_with_options(fake_ip, false));
    assert!(is_public_destination_with_options(fake_ip, true));
    assert!(!is_public_destination_with_options(loopback, true));
    assert!(!is_public_destination_with_options(lan, true));
}
