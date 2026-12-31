use std::io::Write;

use camino::Utf8PathBuf;
use flate2::Compression;
use flate2::write::GzEncoder;

use super::*;

#[test]
fn parses_official_sha256_manifest_accurately() {
    let sample = "\
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  yt-dlp
aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  yt-dlp_linux
bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  *yt-dlp_macos
";
    assert_eq!(
        parse_sha256_for_asset(sample, "yt-dlp_linux").as_deref(),
        Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
    );
    assert_eq!(
        parse_sha256_for_asset(sample, "yt-dlp_macos").as_deref(),
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
    );
    assert_eq!(parse_sha256_for_asset(sample, "yt-dlp_missing"), None);
}

#[test]
fn parses_github_release_asset_digest_and_rejects_invalid_cases() {
    let valid_json = r#"{
        "tag_name": "b6.1.1",
        "assets": [
            {
                "name": "ffmpeg-darwin-arm64.gz",
                "browser_download_url": "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-darwin-arm64.gz",
                "digest": "sha256:8923876AFA8DB5585022D7860EC7E589AF192F441C56793971276D450ED3BBFA"
            },
            {
                "name": "ffmpeg-no-digest.gz",
                "browser_download_url": "https://github.com/example/ffmpeg-no-digest.gz"
            },
            {
                "name": "ffmpeg-insecure.gz",
                "browser_download_url": "http://example.com/ffmpeg.gz",
                "digest": "sha256:8923876afa8db5585022d7860ec7e589af192f441c56793971276d450ed3bbfa"
            }
        ]
    }"#;

    let (url, sha) = parse_github_release_asset(valid_json, "ffmpeg-darwin-arm64.gz").unwrap();
    assert_eq!(
        url,
        "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-darwin-arm64.gz"
    );
    assert_eq!(
        sha,
        "8923876afa8db5585022d7860ec7e589af192f441c56793971276d450ed3bbfa"
    );

    assert!(parse_github_release_asset(valid_json, "ffmpeg-no-digest.gz").is_err());
    assert!(parse_github_release_asset(valid_json, "ffmpeg-insecure.gz").is_err());
    assert!(parse_github_release_asset(valid_json, "ffmpeg-missing.gz").is_err());
}

#[test]
fn decompress_gzip_bounded_extracts_payload_and_enforces_limit() {
    let payload = b"fake-ffmpeg-binary-payload-1234567890";
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(payload).unwrap();
    let gz = encoder.finish().unwrap();

    let extracted = decompress_gzip_bounded(&gz, 1024).unwrap();
    assert_eq!(extracted, payload);

    // 超过解压体积上限时必须拒绝
    let err = decompress_gzip_bounded(&gz, 8).unwrap_err();
    assert!(
        err.to_string()
            .contains("ffmpeg_decompressed_size_exceeded")
    );
}

#[test]
fn resolves_managed_ytdlp_before_system_path() {
    let tmp = std::env::temp_dir().join(format!("melo-tools-test-{}", Uuid::new_v4()));
    let tools_dir = tmp.join("tools");
    std::fs::create_dir_all(&tools_dir).unwrap();

    let mut settings = Settings::default();
    settings.database.path = Utf8PathBuf::from_path_buf(tmp.join("melo.db")).unwrap();

    let managed = managed_ytdlp_path(&settings);
    std::fs::write(&managed, b"stub").unwrap();

    let (resolved, source) = resolve_ytdlp_bin(&settings);
    assert_eq!(source, ToolSource::Managed);
    assert_eq!(resolved, managed);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn missing_configured_ffmpeg_path_falls_back_to_managed_or_system_path() {
    let tmp = std::env::temp_dir().join(format!("melo-ffmpeg-fallback-{}", Uuid::new_v4()));
    let tools_dir = tmp.join("tools");
    std::fs::create_dir_all(&tools_dir).unwrap();

    let mut settings = Settings::default();
    settings.database.path = Utf8PathBuf::from_path_buf(tmp.join("melo.db")).unwrap();
    // 模拟跨机迁移过来的旧宿主机路径（当前机器磁盘不存在）
    settings.stream.ffmpeg_path = Some(Utf8PathBuf::from("/nonexistent/other-os/bin/ffmpeg"));

    // 1. 托管目录存在时优先回退到托管目录
    let managed = managed_ffmpeg_path(&settings);
    std::fs::write(&managed, b"stub").unwrap();
    let (resolved, source) = resolve_ffmpeg_bin_with_env(&settings, None);
    assert_eq!(source, ToolSource::Managed);
    assert_eq!(resolved, managed);

    // 2. 托管目录不存在时回退到系统 PATH
    std::fs::remove_file(&managed).unwrap();
    let (_resolved, source) = resolve_ffmpeg_bin_with_env(&settings, None);
    assert_eq!(source, ToolSource::SystemPath);

    // 3. 当 config.toml 配置的路径在本机真实存在时仍使用 Configured
    let existing_custom = tmp.join("custom-ffmpeg");
    std::fs::write(&existing_custom, b"stub").unwrap();
    settings.stream.ffmpeg_path =
        Some(Utf8PathBuf::from_path_buf(existing_custom.clone()).unwrap());
    let (resolved, source) = resolve_ffmpeg_bin_with_env(&settings, None);
    assert_eq!(source, ToolSource::Configured);
    assert_eq!(resolved, existing_custom);

    // 4. 显式环境变量 MELO_FFMPEG_BIN 保持最高优先级且不做静默回退
    let (resolved, source) = resolve_ffmpeg_bin_with_env(&settings, Some("/explicit/env/ffmpeg"));
    assert_eq!(source, ToolSource::Configured);
    assert_eq!(resolved, PathBuf::from("/explicit/env/ffmpeg"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn remove_managed_ffmpeg_deletes_managed_file_and_updates_status() {
    let tmp = std::env::temp_dir().join(format!("melo-ffmpeg-remove-{}", Uuid::new_v4()));
    let tools_dir = tmp.join("tools");
    std::fs::create_dir_all(&tools_dir).unwrap();

    let mut settings = Settings::default();
    settings.database.path = Utf8PathBuf::from_path_buf(tmp.join("melo.db")).unwrap();

    let managed = managed_ffmpeg_path(&settings);
    std::fs::write(&managed, b"stub").unwrap();
    assert!(managed.is_file());

    let status = remove_managed_ffmpeg(&settings).await.unwrap();
    assert!(!managed.exists());
    assert!(!status.ffmpeg.managed_installed);

    let _ = std::fs::remove_dir_all(&tmp);
}
