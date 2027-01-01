use super::{
    collect_uploadable_audio_files, is_supported_upload_audio_path, percent_encode_query_value,
};
use std::path::Path;

#[test]
fn supported_extension_check_is_case_insensitive_and_strict() {
    assert!(is_supported_upload_audio_path(Path::new("track.FLAC")));
    assert!(is_supported_upload_audio_path(Path::new("song.opus")));
    assert!(is_supported_upload_audio_path(Path::new("song.wv")));
    assert!(!is_supported_upload_audio_path(Path::new("notes.txt")));
    assert!(!is_supported_upload_audio_path(Path::new("cover.jpg")));
    assert!(!is_supported_upload_audio_path(Path::new("no_ext")));
}

#[test]
fn collect_uploadable_audio_files_recursively_expands_and_filters_hidden_and_non_audio() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Album");
    let sub = root.join("Disc 1");
    let hidden_dir = root.join(".hidden_dir");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(&hidden_dir).unwrap();

    let f1 = root.join("01.flac");
    let f2 = sub.join("02.MP3");
    let hidden_file = root.join(".DS_Store");
    let hidden_audio = sub.join("._02.mp3");
    let hidden_nested = hidden_dir.join("03.flac");
    let cover = root.join("cover.jpg");

    std::fs::write(&f1, b"flac").unwrap();
    std::fs::write(&f2, b"mp3").unwrap();
    std::fs::write(&hidden_file, b"ds").unwrap();
    std::fs::write(&hidden_audio, b"appledouble").unwrap();
    std::fs::write(&hidden_nested, b"hidden").unwrap();
    std::fs::write(&cover, b"jpg").unwrap();

    let (collected, skipped) = collect_uploadable_audio_files(&[
        root.to_string_lossy().into_owned(),
        f1.to_string_lossy().into_owned(), // 重复拖入同一文件应自动去重
    ]);

    assert_eq!(collected.len(), 2);
    assert!(collected.contains(&f1));
    assert!(collected.contains(&f2));
    // .DS_Store, ._02.mp3, .hidden_dir, cover.jpg 共跳过 4 项
    assert_eq!(skipped, 4);
}

#[test]
fn percent_encode_query_value_encodes_spaces_and_unicode() {
    assert_eq!(
        percent_encode_query_value("01 Hello World (Live).flac"),
        "01%20Hello%20World%20%28Live%29.flac"
    );
    assert_eq!(
        percent_encode_query_value("晴天.flac"),
        "%E6%99%B4%E5%A4%A9.flac"
    );
}
