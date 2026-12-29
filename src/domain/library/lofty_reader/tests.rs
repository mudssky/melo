use super::LoftyMetadataReader;
use crate::domain::library::metadata::MetadataReader;

/// 构造包含 ID3v2.4 标签 + 1044 字节 junk 填充 + 合法 MPEG 帧的最小 MP3 字节流。
fn build_mp3_with_leading_junk() -> Vec<u8> {
    // ID3v2.4 header (10 bytes) + TIT2 frame ("Test")
    let title_frame: &[u8] = &[
        b'T', b'I', b'T', b'2', // frame id
        0x00, 0x00, 0x00, 0x05, // syncsafe size = 5
        0x00, 0x00, // flags
        0x03, // UTF-8
        b'T', b'e', b's', b't',
    ];
    let tag_size = title_frame.len() as u32;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ID3");
    bytes.extend_from_slice(&[0x04, 0x00, 0x00]); // v2.4.0, no flags
    bytes.extend_from_slice(&[
        ((tag_size >> 21) & 0x7F) as u8,
        ((tag_size >> 14) & 0x7F) as u8,
        ((tag_size >> 7) & 0x7F) as u8,
        (tag_size & 0x7F) as u8,
    ]);
    bytes.extend_from_slice(title_frame);

    // 1044 字节非零 junk 间隔，模拟真实曲库中导致纯魔数探测返回 None 的异常 MP3
    bytes.extend(std::iter::repeat_n(0x42u8, 1044));

    // 两个连续合法 MPEG1 Layer3 128kbps 44.1kHz stereo 帧（每帧 417 字节）
    for _ in 0..2 {
        let mut frame = vec![0u8; 417];
        frame[0] = 0xFF;
        frame[1] = 0xFB;
        frame[2] = 0x90;
        frame[3] = 0x00;
        bytes.extend_from_slice(&frame);
    }
    bytes
}

#[test]
fn lofty_reader_handles_mp3_with_junk_between_id3_and_mpeg_frames() {
    let dir = tempfile::tempdir().unwrap();
    let mp3_path = dir.path().join("junk-padded.mp3");
    std::fs::write(&mp3_path, build_mp3_with_leading_junk()).unwrap();

    let meta = LoftyMetadataReader.read(&mp3_path).unwrap();
    assert_eq!(meta.title, "Test");
    assert_eq!(meta.format.as_deref(), Some("mp3"));
    assert_eq!(meta.sample_rate, Some(44_100));
}
