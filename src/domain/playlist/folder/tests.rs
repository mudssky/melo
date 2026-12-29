use super::{matches_folder_dir, normalize_relative_dir};

#[test]
fn normalize_relative_dir_sanitizes_slashes_and_rejects_traversal() {
    assert_eq!(normalize_relative_dir("").unwrap(), "");
    assert_eq!(normalize_relative_dir(" / ").unwrap(), "");
    assert_eq!(
        normalize_relative_dir(r"\Singer\洛天依/").unwrap(),
        "Singer/洛天依"
    );
    assert!(normalize_relative_dir("../etc").is_err());
    assert!(normalize_relative_dir("Singer/../Other").is_err());
}

#[test]
fn matches_folder_dir_distinguishes_recursive_and_direct_modes() {
    assert!(matches_folder_dir(
        "VocaloidCN/赤伶.flac",
        "VocaloidCN",
        true
    ));
    assert!(matches_folder_dir(
        "VocaloidCN/赤伶.flac",
        "VocaloidCN",
        false
    ));
    assert!(matches_folder_dir(
        "Singer/洛天依/专辑A/歌.flac",
        "Singer",
        true
    ));
    assert!(!matches_folder_dir(
        "Singer/洛天依/专辑A/歌.flac",
        "Singer",
        false
    ));
    // 防止前缀误匹配（VocaloidCN 不能匹配 VocaloidCN2）
    assert!(!matches_folder_dir(
        "VocaloidCN2/歌.flac",
        "VocaloidCN",
        true
    ));
    assert!(matches_folder_dir("root-song.mp3", "", false));
    assert!(!matches_folder_dir("Sub/song.mp3", "", false));
    assert!(matches_folder_dir("Sub/song.mp3", "", true));
}
