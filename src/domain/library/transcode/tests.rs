use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use futures_util::StreamExt;

use super::{
    PrewarmStatus, StreamDeliveryMode, StreamFormat, StreamQuality, StreamResolution,
    StreamTranscoder, TranscodeKey, TranscodeRequest, is_managed_cache_file, should_passthrough,
};

#[test]
fn parse_optional_quality_and_format_handle_defaults_case_and_invalid() {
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

    assert_eq!(StreamFormat::parse_optional(None).unwrap(), None);
    assert_eq!(
        StreamFormat::parse_optional(Some("OPUS")).unwrap(),
        Some(StreamFormat::Opus)
    );
    assert_eq!(
        StreamFormat::parse_optional(Some("ogg")).unwrap(),
        Some(StreamFormat::Opus)
    );
    assert_eq!(
        StreamFormat::parse_optional(Some("mp3")).unwrap(),
        Some(StreamFormat::Mp3)
    );
    assert_eq!(
        StreamFormat::parse_optional(Some("m4a")).unwrap(),
        Some(StreamFormat::M4a)
    );
    assert_eq!(
        StreamFormat::parse_optional(Some("wma")).unwrap_err(),
        "invalid_stream_format"
    );
    assert_eq!(
        StreamFormat::Opus.bitrate_kbps(StreamQuality::Balanced),
        Some(160)
    );
    assert_eq!(
        StreamFormat::Mp3.bitrate_kbps(StreamQuality::Balanced),
        Some(192)
    );
}

#[test]
fn should_passthrough_avoids_reencoding_compatible_low_bitrate_lossy() {
    assert!(should_passthrough(
        StreamQuality::Original,
        Some("flac"),
        Some(1000)
    ));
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
    assert!(!should_passthrough(
        StreamQuality::Saver,
        Some("mp3"),
        Some(320)
    ));
    assert!(!should_passthrough(
        StreamQuality::Balanced,
        Some("m4a"),
        None
    ));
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
    for format in [StreamFormat::Opus, StreamFormat::Mp3, StreamFormat::M4a] {
        let key = TranscodeKey {
            song_id: 42,
            file_mtime: 1_735_459_200,
            file_size: 35_000_000,
            quality: StreamQuality::Balanced,
            format,
        };
        assert!(is_managed_cache_file(&key.cache_file_name()));
    }
    assert!(!is_managed_cache_file("notes.txt"));
    assert!(!is_managed_cache_file(".tmp-abc.ogg"));
    assert!(!is_managed_cache_file("s42-123-456-original.ogg"));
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
            format: Some(StreamFormat::Opus),
            offset_seconds: None,
            head_only: false,
        })
        .await
        .unwrap();

    assert!(matches!(
        res,
        StreamResolution::Original {
            mode: StreamDeliveryMode::FallbackOriginal
        }
    ));
}

/// 构造支持文件模式与 `pipe:1` 分块流式输出的 mock ffmpeg 脚本。
#[cfg(unix)]
fn create_mock_ffmpeg_script(
    dir: &Path,
    counter_file: &Path,
    args_log: &Path,
    chunk_bytes: usize,
    chunk_count: usize,
    chunk_delay_secs: &str,
) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let script = dir.join("mock-ffmpeg.sh");
    let content = format!(
        "#!/usr/bin/env bash\n\
         set -euo pipefail\n\
         echo 1 >> \"{counter}\"\n\
         printf '%s\\n' \"$*\" >> \"{args_log}\"\n\
         out=\"${{@: -1}}\"\n\
         if [ \"$out\" = \"pipe:1\" ]; then\n\
           for i in $(seq 1 {chunks}); do\n\
             head -c {chunk_bytes} /dev/zero | tr '\\0' 'A'\n\
             if [ \"$i\" -lt {chunks} ]; then sleep {delay}; fi\n\
           done\n\
         else\n\
           sleep {delay}\n\
           head -c {total} /dev/zero | tr '\\0' 'M' > \"$out\"\n\
         fi\n",
        counter = counter_file.display(),
        args_log = args_log.display(),
        chunks = chunk_count,
        chunk_bytes = chunk_bytes,
        delay = chunk_delay_secs,
        total = chunk_bytes * chunk_count,
    );
    std::fs::write(&script, content).unwrap();
    let mut perms = std::fs::metadata(&script).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&script, perms).unwrap();
    script
}

#[cfg(unix)]
#[tokio::test]
async fn live_tee_streams_first_chunk_before_finish_shares_singleflight_and_caches() {
    let temp = tempfile::tempdir().unwrap();
    let cache_dir = temp.path().join("transcode");
    let counter_file = temp.path().join("ffmpeg-runs.log");
    let args_log = temp.path().join("ffmpeg-args.log");
    let src = temp.path().join("song.flac");
    std::fs::write(&src, b"flac-source-bytes").unwrap();

    // 4 块 × 256 字节，每块间隔 0.12s（整曲约 0.36s），验证首包在 < 0.2s 就立刻流式返回。
    let mock_ffmpeg =
        create_mock_ffmpeg_script(temp.path(), &counter_file, &args_log, 256, 4, "0.12");
    let transcoder = StreamTranscoder::for_test(
        cache_dir.clone(),
        1500,
        2,
        Duration::from_secs(15),
        Some(mock_ffmpeg),
    );

    let started = Instant::now();
    let mut handles = Vec::new();
    for _ in 0..3 {
        let t = transcoder.clone();
        let src_clone = src.clone();
        handles.push(tokio::spawn(async move {
            let res = t
                .resolve_stream(TranscodeRequest {
                    song_id: 10,
                    source_path: &src_clone,
                    file_size: 17,
                    file_mtime: 1000,
                    source_format: Some("flac"),
                    source_bitrate_kbps: Some(900),
                    source_sample_rate: Some(96_000),
                    quality: StreamQuality::Balanced,
                    format: Some(StreamFormat::Opus),
                    offset_seconds: None,
                    head_only: false,
                })
                .await
                .unwrap();
            let first_ready = Instant::now();
            match res {
                StreamResolution::LiveStream {
                    mut stream,
                    format,
                    mode,
                    ..
                } => {
                    assert_eq!(format, StreamFormat::Opus);
                    assert_eq!(mode, StreamDeliveryMode::TranscodedLive);
                    let mut collected = Vec::new();
                    while let Some(chunk) = stream.next().await {
                        collected.extend_from_slice(&chunk.unwrap());
                    }
                    (first_ready, collected)
                }
                _ => panic!("expected LiveStream for slow streaming mock"),
            }
        }));
    }

    for h in handles {
        let (first_ready, bytes) = h.await.unwrap();
        assert_eq!(bytes.len(), 1024);
        assert!(
            first_ready.duration_since(started) < Duration::from_millis(320),
            "首块就绪应早于整曲转码结束: {:?}",
            first_ready.duration_since(started)
        );
    }

    let run_count = std::fs::read_to_string(&counter_file)
        .unwrap()
        .lines()
        .count();
    assert_eq!(run_count, 1, "并发同键实时流应共享同一次 ffmpeg 进程");

    // 后台落盘后再次请求 -> 直接命中磁盘缓存，不再拉起 ffmpeg。
    tokio::time::sleep(Duration::from_millis(50)).await;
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
            format: Some(StreamFormat::Opus),
            offset_seconds: None,
            head_only: false,
        })
        .await
        .unwrap();
    let first_path = match cached {
        StreamResolution::Transcoded {
            cache_path,
            format,
            mode,
            ..
        } => {
            assert_eq!(format, StreamFormat::Opus);
            assert_eq!(mode, StreamDeliveryMode::TranscodedCache);
            cache_path
        }
        _ => panic!("expected TranscodedCache after live stream finished"),
    };
    assert_eq!(
        std::fs::read_to_string(&counter_file)
            .unwrap()
            .lines()
            .count(),
        1
    );

    // 放入无关文件，验证新转码触发 LRU 淘汰旧 .ogg 缓存时不会误删无关文件。
    let unrelated = cache_dir.join("keep-me.txt");
    std::fs::write(&unrelated, b"user-file").unwrap();
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&first_path) {
        let _ = file.set_modified(SystemTime::now() - Duration::from_secs(10));
    }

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
            format: Some(StreamFormat::Opus),
            offset_seconds: None,
            head_only: false,
        })
        .await
        .unwrap();
    if let StreamResolution::LiveStream { mut stream, .. } = second {
        while let Some(chunk) = stream.next().await {
            let _ = chunk.unwrap();
        }
    }
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(!first_path.exists(), "超出上限时最旧缓存应被 LRU 淘汰");
    assert!(unrelated.exists(), "非受控文件绝不能被 LRU 误删");
}

#[cfg(unix)]
#[tokio::test]
async fn live_stream_disconnect_cancels_ffmpeg_and_cleans_tmp_and_seek_uses_input_ss() {
    let temp = tempfile::tempdir().unwrap();
    let cache_dir = temp.path().join("transcode");
    let counter_file = temp.path().join("ffmpeg-runs.log");
    let args_log = temp.path().join("ffmpeg-args.log");
    let src = temp.path().join("long.flac");
    std::fs::write(&src, b"flac-long-bytes").unwrap();

    // 每块间隔 0.5s 共 8 块（总计 3.5s），客户端读第一块后立刻断连 -> 应取消后台任务并清理 .tmp。
    let mock_ffmpeg =
        create_mock_ffmpeg_script(temp.path(), &counter_file, &args_log, 256, 8, "0.5");
    let transcoder = StreamTranscoder::for_test(
        cache_dir.clone(),
        1024 * 1024,
        2,
        Duration::from_secs(15),
        Some(mock_ffmpeg),
    );

    let res = transcoder
        .resolve_stream(TranscodeRequest {
            song_id: 77,
            source_path: &src,
            file_size: 15,
            file_mtime: 1000,
            source_format: Some("flac"),
            source_bitrate_kbps: Some(900),
            source_sample_rate: Some(44_100),
            quality: StreamQuality::Balanced,
            format: Some(StreamFormat::Mp3),
            offset_seconds: None,
            head_only: false,
        })
        .await
        .unwrap();

    match res {
        StreamResolution::LiveStream { mut stream, .. } => {
            let first = stream.next().await.unwrap().unwrap();
            assert_eq!(first.len(), 256);
            // 模拟用户快速切歌断开连接
            drop(stream);
        }
        _ => panic!("expected LiveStream"),
    }

    tokio::time::sleep(Duration::from_millis(200)).await;
    let remaining: Vec<_> = std::fs::read_dir(&cache_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        remaining.is_empty(),
        "客户端中途断连后应取消转码并清理临时文件，实际残留: {remaining:?}"
    );

    // 验证 offset > 0 Seek 路径传入 `-ss 42.500` 且不写入缓存目录。
    let seek_res = transcoder
        .resolve_stream(TranscodeRequest {
            song_id: 77,
            source_path: &src,
            file_size: 15,
            file_mtime: 1000,
            source_format: Some("flac"),
            source_bitrate_kbps: Some(900),
            source_sample_rate: Some(44_100),
            quality: StreamQuality::Balanced,
            format: Some(StreamFormat::Opus),
            offset_seconds: Some(42.5),
            head_only: false,
        })
        .await
        .unwrap();
    match seek_res {
        StreamResolution::LiveStream {
            mut stream,
            mode,
            offset_seconds,
            ..
        } => {
            assert_eq!(mode, StreamDeliveryMode::TranscodedSeek);
            assert_eq!(offset_seconds, Some(42.5));
            let first = stream.next().await.unwrap().unwrap();
            assert!(!first.is_empty());
            drop(stream);
        }
        _ => panic!("expected LiveStream for offset seek"),
    }
    let logged = std::fs::read_to_string(&args_log).unwrap();
    assert!(
        logged.contains("-ss 42.500 -i"),
        "offset seek 应使用输入级 -ss 放在 -i 之前，实际命令: {logged}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn prewarm_queues_background_cache_and_subsequent_prewarm_reports_ready() {
    let temp = tempfile::tempdir().unwrap();
    let cache_dir = temp.path().join("transcode");
    let counter_file = temp.path().join("ffmpeg-runs.log");
    let args_log = temp.path().join("ffmpeg-args.log");
    let src = temp.path().join("next.flac");
    std::fs::write(&src, b"flac-next").unwrap();

    let mock_ffmpeg =
        create_mock_ffmpeg_script(temp.path(), &counter_file, &args_log, 256, 2, "0.04");
    let transcoder = StreamTranscoder::for_test(
        cache_dir.clone(),
        1024 * 1024,
        2,
        Duration::from_secs(15),
        Some(mock_ffmpeg),
    );

    let (status, quality, format) = transcoder
        .prewarm_stream(TranscodeRequest {
            song_id: 88,
            source_path: &src,
            file_size: 9,
            file_mtime: 1000,
            source_format: Some("flac"),
            source_bitrate_kbps: Some(900),
            source_sample_rate: Some(44_100),
            quality: StreamQuality::Balanced,
            format: Some(StreamFormat::Opus),
            offset_seconds: None,
            head_only: false,
        })
        .await
        .unwrap();
    assert_eq!(status, PrewarmStatus::Queued);
    assert_eq!(quality, StreamQuality::Balanced);
    assert_eq!(format, Some(StreamFormat::Opus));

    tokio::time::sleep(Duration::from_millis(250)).await;
    let (status_after, _, _) = transcoder
        .prewarm_stream(TranscodeRequest {
            song_id: 88,
            source_path: &src,
            file_size: 9,
            file_mtime: 1000,
            source_format: Some("flac"),
            source_bitrate_kbps: Some(900),
            source_sample_rate: Some(44_100),
            quality: StreamQuality::Balanced,
            format: Some(StreamFormat::Opus),
            offset_seconds: None,
            head_only: false,
        })
        .await
        .unwrap();
    assert_eq!(status_after, PrewarmStatus::Ready);
}
