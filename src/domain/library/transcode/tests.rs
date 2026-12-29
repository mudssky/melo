use std::path::Path;
use std::time::{Duration, SystemTime};

use super::{
    StreamDeliveryMode, StreamQuality, StreamResolution, StreamTranscoder, TranscodeKey,
    TranscodeRequest, is_managed_cache_file, should_passthrough,
};

#[test]
fn parse_optional_quality_handles_defaults_case_and_invalid() {
    assert_eq!(
        StreamQuality::parse_optional(None).unwrap(),
        StreamQuality::Original
    );
    assert_eq!(
        StreamQuality::parse_optional(Some("  ")).unwrap(),
        StreamQuality::Original
    );
    assert_eq!(
        StreamQuality::parse_optional(Some("Balanced")).unwrap(),
        StreamQuality::Balanced
    );
    assert_eq!(
        StreamQuality::parse_optional(Some("SAVER")).unwrap(),
        StreamQuality::Saver
    );
    assert_eq!(
        StreamQuality::parse_optional(Some("high")).unwrap(),
        StreamQuality::High
    );
    assert_eq!(
        StreamQuality::parse_optional(Some("ultra")).unwrap_err(),
        "invalid_stream_quality"
    );
}

#[test]
fn should_passthrough_avoids_reencoding_compatible_low_bitrate_lossy() {
    assert!(should_passthrough(
        StreamQuality::Original,
        Some("flac"),
        Some(1000)
    ));
    // 已知低/同码率兼容有损格式直接透传，不做二次有损劣化
    assert!(should_passthrough(
        StreamQuality::Balanced,
        Some("mp3"),
        Some(192)
    ));
    assert!(should_passthrough(
        StreamQuality::Balanced,
        Some("mp3"),
        Some(128)
    ));
    assert!(should_passthrough(
        StreamQuality::High,
        Some("m4a"),
        Some(256)
    ));
    // 高码率有损在低档位仍需转码省流
    assert!(!should_passthrough(
        StreamQuality::Saver,
        Some("mp3"),
        Some(320)
    ));
    // 未知码率 m4a 可能是 ALAC 无损，不能盲目直通
    assert!(!should_passthrough(
        StreamQuality::Balanced,
        Some("m4a"),
        None
    ));
    // 无损与冷门格式始终转码
    assert!(!should_passthrough(
        StreamQuality::Balanced,
        Some("flac"),
        Some(128)
    ));
    assert!(!should_passthrough(
        StreamQuality::High,
        Some("ape"),
        Some(128)
    ));
}

#[test]
fn managed_cache_file_matcher_guards_unrelated_files() {
    let key = TranscodeKey {
        song_id: 42,
        file_mtime: 1_735_459_200,
        file_size: 35_000_000,
        quality: StreamQuality::Balanced,
    };
    assert!(is_managed_cache_file(&key.cache_file_name()));
    assert!(!is_managed_cache_file("notes.txt"));
    assert!(!is_managed_cache_file(".tmp-abc.m4a"));
    assert!(!is_managed_cache_file("s42-123-456-original.m4a"));
}

#[tokio::test]
async fn fallback_to_original_when_ffmpeg_missing() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("demo.flac");
    std::fs::write(&src, b"fake-flac").unwrap();

    let transcoder = StreamTranscoder::for_test(
        temp.path().join("cache"),
        1024 * 1024,
        2,
        Duration::from_secs(30),
        None,
    );
    assert!(!transcoder.is_available());

    let res = transcoder
        .resolve_stream(TranscodeRequest {
            song_id: 1,
            source_path: &src,
            file_size: 9,
            file_mtime: 100,
            source_format: Some("flac"),
            source_bitrate_kbps: Some(900),
            source_sample_rate: Some(44_100),
            quality: StreamQuality::Balanced,
        })
        .await
        .unwrap();

    assert_eq!(
        res,
        StreamResolution::Original {
            mode: StreamDeliveryMode::FallbackOriginal
        }
    );
}

#[cfg(unix)]
fn create_mock_ffmpeg_script(
    dir: &Path,
    counter_file: &Path,
    payload_size: usize,
) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let script = dir.join("mock-ffmpeg.sh");
    let content = format!(
        "#!/usr/bin/env bash\nset -euo pipefail\necho 1 >> \"{}\"\nsleep 0.08\nout=\"${{@: -1}}\"\nhead -c {} /dev/zero > \"$out\"\n",
        counter_file.display(),
        payload_size
    );
    std::fs::write(&script, content).unwrap();
    let mut perms = std::fs::metadata(&script).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script, perms).unwrap();
    script
}

#[cfg(unix)]
#[tokio::test]
async fn singleflight_cache_hit_invalidation_and_lru_eviction() {
    let temp = tempfile::tempdir().unwrap();
    let cache_dir = temp.path().join("transcode");
    let counter_file = temp.path().join("ffmpeg-runs.log");
    let src = temp.path().join("song.flac");
    std::fs::write(&src, b"flac-source-bytes").unwrap();

    // 每次产出 1024 字节，缓存上限 1500 字节 -> 最多同时保留 1 个缓存文件
    let mock_ffmpeg = create_mock_ffmpeg_script(temp.path(), &counter_file, 1024);
    let transcoder = StreamTranscoder::for_test(
        cache_dir.clone(),
        1500,
        2,
        Duration::from_secs(15),
        Some(mock_ffmpeg),
    );
    assert!(transcoder.is_available());

    // 1. 4 路并发同键请求 -> singleflight 合并为仅执行 1 次 mock ffmpeg
    let mut handles = Vec::new();
    for _ in 0..4 {
        let t = transcoder.clone();
        let src_clone = src.clone();
        handles.push(tokio::spawn(async move {
            t.resolve_stream(TranscodeRequest {
                song_id: 10,
                source_path: &src_clone,
                file_size: 17,
                file_mtime: 1000,
                source_format: Some("flac"),
                source_bitrate_kbps: Some(900),
                source_sample_rate: Some(96_000),
                quality: StreamQuality::Balanced,
            })
            .await
            .unwrap()
        }));
    }
    let mut first_path = None;
    for h in handles {
        match h.await.unwrap() {
            StreamResolution::Transcoded { cache_path, .. } => {
                first_path = Some(cache_path);
            }
            other => panic!("expected transcoded result, got {other:?}"),
        }
    }
    let first_path = first_path.unwrap();
    assert!(first_path.exists());
    let run_count = std::fs::read_to_string(&counter_file)
        .unwrap()
        .lines()
        .count();
    assert_eq!(run_count, 1, "并发同键请求应只触发一次转码");

    // 2. 再次请求同键 -> 直接命中磁盘缓存，不再调用 ffmpeg
    let cached = transcoder
        .resolve_stream(TranscodeRequest {
            song_id: 10,
            source_path: &src,
            file_size: 17,
            file_mtime: 1000,
            source_format: Some("flac"),
            source_bitrate_kbps: Some(900),
            source_sample_rate: Some(96_000),
            quality: StreamQuality::Balanced,
        })
        .await
        .unwrap();
    assert_eq!(
        cached,
        StreamResolution::Transcoded {
            cache_path: first_path.clone(),
            mode: StreamDeliveryMode::TranscodedCache,
            quality: StreamQuality::Balanced,
        }
    );
    assert_eq!(
        std::fs::read_to_string(&counter_file)
            .unwrap()
            .lines()
            .count(),
        1
    );

    // 放入一个无关文件，验证 LRU 淘汰绝不误删非受控文件
    let unrelated = cache_dir.join("keep-me.txt");
    std::fs::write(&unrelated, b"user-file").unwrap();
    // 将旧缓存 mtime 拨早 10 秒确保排序稳定
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&first_path) {
        let _ = file.set_modified(SystemTime::now() - Duration::from_secs(10));
    }

    // 3. 源文件 mtime 变更 -> 缓存键失效重新转码，并触发 LRU 淘汰旧缓存
    let second = transcoder
        .resolve_stream(TranscodeRequest {
            song_id: 10,
            source_path: &src,
            file_size: 17,
            file_mtime: 2000,
            source_format: Some("flac"),
            source_bitrate_kbps: Some(900),
            source_sample_rate: Some(44_100),
            quality: StreamQuality::Balanced,
        })
        .await
        .unwrap();
    let second_path = match second {
        StreamResolution::Transcoded {
            cache_path, mode, ..
        } => {
            assert_eq!(mode, StreamDeliveryMode::Transcoded);
            cache_path
        }
        other => panic!("expected fresh transcode, got {other:?}"),
    };
    assert_ne!(second_path, first_path);
    assert!(second_path.exists());
    assert!(!first_path.exists(), "超出上限时最旧缓存应被 LRU 淘汰");
    assert!(unrelated.exists(), "非受控文件绝不能被 LRU 误删");
}
