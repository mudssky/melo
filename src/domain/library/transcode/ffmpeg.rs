//! 外部 `ffmpeg` 能力探测、流式转码命令构建与 M4A 整曲落盘执行。

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::types::StreamFormat;

/// 探测到的外部 `ffmpeg` 可执行能力信息。
#[derive(Debug, Clone)]
pub(super) struct FfmpegBinary {
    pub(super) path: PathBuf,
    pub(super) version_line: String,
    pub(super) has_libopus: bool,
    pub(super) has_libmp3lame: bool,
}

/// 构造流式转码 `ffmpeg` 命令（输出到 `pipe:1`）。
pub(super) fn build_streaming_ffmpeg_command(
    ffmpeg_path: &Path,
    source_path: &Path,
    bitrate_kbps: u32,
    format: StreamFormat,
    source_sample_rate: Option<u32>,
    offset_seconds: Option<f64>,
) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error");

    // 输入级 `-ss`：直接跳到目标时间帧附近，避免从 0 秒解码丢弃。
    if let Some(offset) = offset_seconds.filter(|s| *s > 0.0) {
        cmd.arg("-ss").arg(format!("{offset:.3}"));
    }

    cmd.arg("-i")
        .arg(source_path)
        .arg("-vn")
        .arg("-sn")
        .arg("-dn")
        .arg("-map")
        .arg("0:a:0");

    match format {
        StreamFormat::Opus => {
            cmd.arg("-c:a")
                .arg("libopus")
                .arg("-b:a")
                .arg(format!("{bitrate_kbps}k"))
                .arg("-vbr")
                .arg("on")
                .arg("-ar")
                .arg("48000")
                .arg("-ac")
                .arg("2")
                .arg("-f")
                .arg("ogg")
                .arg("pipe:1");
        }
        StreamFormat::Mp3 => {
            cmd.arg("-c:a")
                .arg("libmp3lame")
                .arg("-b:a")
                .arg(format!("{bitrate_kbps}k"));
            if source_sample_rate.is_some_and(|sr| sr > 48_000) {
                cmd.arg("-ar").arg("48000");
            }
            cmd.arg("-f").arg("mp3").arg("pipe:1");
        }
        StreamFormat::M4a => {
            cmd.arg("-c:a")
                .arg("aac")
                .arg("-b:a")
                .arg(format!("{bitrate_kbps}k"));
            if source_sample_rate.is_some_and(|sr| sr > 48_000) {
                cmd.arg("-ar").arg("48000");
            }
            cmd.arg("-movflags")
                .arg("+frag_keyframe+empty_moov+default_base_moof")
                .arg("-f")
                .arg("mp4")
                .arg("pipe:1");
        }
    }

    cmd
}

/// 调用外部 `ffmpeg` 子进程将音频转码为 AAC-in-M4A（`+faststart`）临时文件。
pub(super) async fn run_ffmpeg_to_m4a_file(
    ffmpeg_path: &Path,
    source_path: &Path,
    tmp_path: &Path,
    bitrate_kbps: u32,
    source_sample_rate: Option<u32>,
    timeout: Duration,
) -> Result<(), String> {
    let mut cmd = tokio::process::Command::new(ffmpeg_path);
    cmd.kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-y")
        .arg("-i")
        .arg(source_path)
        .arg("-vn")
        .arg("-sn")
        .arg("-dn")
        .arg("-map")
        .arg("0:a:0")
        .arg("-c:a")
        .arg("aac")
        .arg("-b:a")
        .arg(format!("{bitrate_kbps}k"));

    if source_sample_rate.is_some_and(|sr| sr > 48_000) {
        cmd.arg("-ar").arg("48000");
    }

    cmd.arg("-movflags")
        .arg("+faststart")
        .arg("-f")
        .arg("mp4")
        .arg(tmp_path);

    let output = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| format!("stream_transcode_timeout:{}s", timeout.as_secs()))?
        .map_err(|err| format!("stream_transcode_spawn_failed:{err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        let brief = if detail.is_empty() {
            format!("exit_status={}", output.status)
        } else {
            detail.chars().take(240).collect()
        };
        tracing::warn!(
            target: "melo::stream",
            source = %source_path.display(),
            detail = %brief,
            "ffmpeg_transcode_failed"
        );
        return Err(format!("stream_transcode_failed:{brief}"));
    }

    Ok(())
}

/// 轻量探测外部 `ffmpeg` 是否可执行、提取版本首行并检测 `libopus` / `libmp3lame` 编码器。
pub(super) fn probe_ffmpeg(candidate: &Path) -> Option<FfmpegBinary> {
    let output = std::process::Command::new(candidate)
        .arg("-version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ffmpeg")
        .to_string();
    let short_version = first_line
        .split(" Copyright")
        .next()
        .unwrap_or(&first_line)
        .trim()
        .to_string();

    let (has_libopus, has_libmp3lame) = probe_ffmpeg_encoders(candidate);
    Some(FfmpegBinary {
        path: candidate.to_path_buf(),
        version_line: short_version,
        has_libopus,
        has_libmp3lame,
    })
}

/// 探测 `ffmpeg -encoders` 中是否编入 `libopus` 与 `libmp3lame`。
fn probe_ffmpeg_encoders(candidate: &Path) -> (bool, bool) {
    let Ok(output) = std::process::Command::new(candidate)
        .args(["-hide_banner", "-encoders"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return (false, false);
    };
    if !output.status.success() {
        return (false, false);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut has_opus = false;
    let mut has_mp3 = false;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(flags) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        if !flags.starts_with('A') {
            continue;
        }
        if name == "libopus" {
            has_opus = true;
        } else if name == "libmp3lame" {
            has_mp3 = true;
        }
    }
    (has_opus, has_mp3)
}
