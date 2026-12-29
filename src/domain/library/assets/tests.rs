use super::*;

#[test]
fn limits_and_links_are_checked_on_open() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("a.txt");
    std::fs::write(&file, b"123").unwrap();
    assert!(read_asset(&file, 2).is_err());
    assert_eq!(read_asset(&file, 3).unwrap(), b"123");
    #[cfg(unix)]
    {
        let link = tmp.path().join("b.txt");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(safe_file(&link).is_err());
        assert!(find_sidecar_lyrics(&tmp.path().join("b.mp3")).is_none());
        let dir = tmp.path().join("sub");
        std::os::unix::fs::symlink(tmp.path(), &dir).unwrap();
        assert!(safe_file(&dir.join("a.txt")).is_err());
    }
}
