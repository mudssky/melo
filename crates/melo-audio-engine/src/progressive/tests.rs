use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::thread;
use std::time::Duration;

use symphonia::core::io::MediaSource;

use super::create_progressive_file_source;

#[test]
fn progressive_source_streams_incrementally_and_reaches_eof() {
    let (mut source, mut writer) = create_progressive_file_source(Some(12)).unwrap();
    assert!(source.is_seekable());
    assert_eq!(source.byte_len(), Some(12));

    let producer = thread::spawn(move || {
        writer.write_chunk(b"hello ").unwrap();
        thread::sleep(Duration::from_millis(20));
        writer.write_chunk(b"world!").unwrap();
        writer.finish();
    });

    let mut received = Vec::new();
    source.read_to_end(&mut received).unwrap();
    producer.join().unwrap();

    assert_eq!(received, b"hello world!");
    assert_eq!(source.written_bytes(), 12);
}

#[test]
fn progressive_source_supports_seek_within_and_ahead_of_written_bytes() {
    let payload: Vec<u8> = (0u8..=255).collect();
    let total = payload.len() as u64;
    let (mut source, mut writer) = create_progressive_file_source(Some(total)).unwrap();

    // 先写入前 64 字节
    writer.write_chunk(&payload[..64]).unwrap();

    // 在已下载区间内瞬时 Seek 并读取
    assert_eq!(source.seek(SeekFrom::Start(16)).unwrap(), 16);
    let mut head = [0u8; 8];
    source.read_exact(&mut head).unwrap();
    assert_eq!(head, &payload[16..24]);

    // Seek 到尚未写入的后半段，由后台线程补写后自动唤醒读取
    let rest = payload[64..].to_vec();
    let writer_thread = thread::spawn(move || {
        thread::sleep(Duration::from_millis(20));
        writer.write_chunk(&rest).unwrap();
        writer.finish();
    });

    assert_eq!(source.seek(SeekFrom::End(-10)).unwrap(), total - 10);
    let mut tail = [0u8; 10];
    source.read_exact(&mut tail).unwrap();
    writer_thread.join().unwrap();
    assert_eq!(tail, &payload[payload.len() - 10..]);
}

#[test]
fn progressive_source_propagates_cancel_and_writer_error() {
    // 1. 取消唤醒阻塞读取，并通知写入端中止
    let (mut source, mut writer) = create_progressive_file_source(None).unwrap();
    let cancel = source.cancel_handle();
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(15));
        cancel.cancel();
    });
    let mut buf = [0u8; 16];
    let err = source.read(&mut buf).unwrap_err();
    canceller.join().unwrap();
    assert_eq!(err.kind(), ErrorKind::Interrupted);
    assert!(writer.is_cancelled());
    let write_err = writer.write_chunk(b"abc").unwrap_err();
    assert_eq!(write_err.kind(), ErrorKind::BrokenPipe);

    // 2. 写入端报错会传回读取端
    let (mut source2, writer2) = create_progressive_file_source(None).unwrap();
    let failer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(15));
        writer2.fail("network_reset");
    });
    let err2 = source2.read(&mut buf).unwrap_err();
    failer.join().unwrap();
    assert!(err2.to_string().contains("network_reset"));
}
