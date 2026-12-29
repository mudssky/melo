use std::io::Cursor;

use super::compute_audio_hash_from_reader;

fn build_fake_flac(md5: [u8; 16], vorbis_comment_payload: &[u8], audio_frames: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"fLaC");

    // Block 0: STREAMINFO (type=0, not last, len=34)
    out.extend_from_slice(&[0x00, 0x00, 0x00, 34]);
    let mut streaminfo = [0u8; 34];
    streaminfo[18..34].copy_from_slice(&md5);
    out.extend_from_slice(&streaminfo);

    // Block 1: VORBIS_COMMENT (type=4, last=1)
    let vc_len = vorbis_comment_payload.len() as u32;
    out.push(0x80 | 4);
    out.push(((vc_len >> 16) & 0xFF) as u8);
    out.push(((vc_len >> 8) & 0xFF) as u8);
    out.push((vc_len & 0xFF) as u8);
    out.extend_from_slice(vorbis_comment_payload);

    out.extend_from_slice(audio_frames);
    out
}

fn build_id3v2_tag(payload: &[u8]) -> Vec<u8> {
    let sz = payload.len() as u32;
    let mut out = Vec::with_capacity(10 + payload.len());
    out.extend_from_slice(b"ID3");
    out.extend_from_slice(&[0x04, 0x00, 0x00]);
    out.extend_from_slice(&[
        ((sz >> 21) & 0x7F) as u8,
        ((sz >> 14) & 0x7F) as u8,
        ((sz >> 7) & 0x7F) as u8,
        (sz & 0x7F) as u8,
    ]);
    out.extend_from_slice(payload);
    out
}

fn build_fake_mp4(moov_payload: &[u8], mdat_payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    // ftyp box (12 bytes)
    out.extend_from_slice(&12u32.to_be_bytes());
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(b"M4A ");

    // moov box (metadata/tags/cover)
    let moov_size = (8 + moov_payload.len()) as u32;
    out.extend_from_slice(&moov_size.to_be_bytes());
    out.extend_from_slice(b"moov");
    out.extend_from_slice(moov_payload);

    // mdat box (audio payload)
    let mdat_size = (8 + mdat_payload.len()) as u32;
    out.extend_from_slice(&mdat_size.to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(mdat_payload);

    out
}

#[test]
fn flac_uses_streaminfo_md5_and_ignores_tag_or_cover_edits() {
    let md5 = [
        0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54, 0x32,
        0x10,
    ];
    let v1 = build_fake_flac(md5, b"TITLE=Old", b"audio-frames-1");
    let v2 = build_fake_flac(
        md5,
        b"TITLE=New Title With Huge Lyrics & Cover",
        b"audio-frames-1",
    );

    let h1 = compute_audio_hash_from_reader(&mut Cursor::new(v1)).unwrap();
    let h2 = compute_audio_hash_from_reader(&mut Cursor::new(v2)).unwrap();
    assert_eq!(h1, "flac-md5:0123456789abcdeffedcba9876543210");
    assert_eq!(h1, h2);
}

#[test]
fn flac_with_zero_md5_hashes_audio_frames_only_and_ignores_tags() {
    let v1 = build_fake_flac([0u8; 16], b"TITLE=Short", b"real-flac-frame-data-xyz");
    let v2 = build_fake_flac(
        [0u8; 16],
        b"TITLE=Much Longer Updated Title With Lyrics",
        b"real-flac-frame-data-xyz",
    );
    let diff = build_fake_flac([0u8; 16], b"TITLE=Short", b"different-flac-frame-data");

    let h1 = compute_audio_hash_from_reader(&mut Cursor::new(v1)).unwrap();
    let h2 = compute_audio_hash_from_reader(&mut Cursor::new(v2)).unwrap();
    let h3 = compute_audio_hash_from_reader(&mut Cursor::new(diff)).unwrap();
    assert!(h1.starts_with("sample-sha256:"));
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
}

#[test]
fn mp3_audio_hash_ignores_id3v2_and_id3v1_edits() {
    let audio_body = vec![0xFFu8; 200 * 1024];

    let mut v1 = build_id3v2_tag(b"TIT2_OLD");
    v1.extend_from_slice(&audio_body);

    let mut v2 = build_id3v2_tag(b"TIT2_NEW_MUCH_LONGER_WITH_EMBEDDED_LYRICS_AND_COVER");
    v2.extend_from_slice(&audio_body);
    let mut id3v1 = vec![0u8; 128];
    id3v1[0..3].copy_from_slice(b"TAG");
    id3v1[3..8].copy_from_slice(b"Hello");
    v2.extend_from_slice(&id3v1);

    let h1 = compute_audio_hash_from_reader(&mut Cursor::new(v1)).unwrap();
    let h2 = compute_audio_hash_from_reader(&mut Cursor::new(v2)).unwrap();
    assert!(h1.starts_with("sample-sha256:"));
    assert_eq!(h1, h2);
}

#[test]
fn mp4_audio_hash_targets_mdat_and_ignores_moov_tag_changes() {
    let mdat = vec![0xABu8; 120 * 1024];
    let v1 = build_fake_mp4(b"old-moov-tags", &mdat);
    let v2 = build_fake_mp4(b"updated-moov-tags-and-cover-art-bytes-1234567890", &mdat);

    let h1 = compute_audio_hash_from_reader(&mut Cursor::new(v1)).unwrap();
    let h2 = compute_audio_hash_from_reader(&mut Cursor::new(v2)).unwrap();
    assert!(h1.starts_with("sample-sha256:"));
    assert_eq!(h1, h2);
}
