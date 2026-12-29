use tempfile::TempDir;

use super::{
    apply_mirror, is_newer_version, normalize_tag, parse_checksum_for_asset, platform_asset_name,
    replace_binary_atomically, sha256_hex,
};

#[test]
fn semver_and_tag_helpers_handle_standard_releases() {
    assert_eq!(normalize_tag("2.0.1"), "v2.0.1");
    assert_eq!(normalize_tag("v2.0.1"), "v2.0.1");
    assert!(is_newer_version("2.0.0", "2.0.1"));
    assert!(is_newer_version("2.0.1", "2.1.0"));
    assert!(!is_newer_version("2.0.1", "2.0.1"));
    assert!(!is_newer_version("2.1.0", "2.0.9"));
}

#[test]
fn platform_asset_and_mirror_urls_match_release_matrix() {
    assert_eq!(
        platform_asset_name("2.0.0", "linux", "x86_64").unwrap(),
        "melo-v2.0.0-linux-amd64.tar.gz"
    );
    assert_eq!(
        platform_asset_name("v2.0.0", "linux", "aarch64").unwrap(),
        "melo-v2.0.0-linux-arm64.tar.gz"
    );
    assert_eq!(
        platform_asset_name("2.0.0", "macos", "aarch64").unwrap(),
        "melo-v2.0.0-darwin-arm64.tar.gz"
    );
    assert_eq!(
        platform_asset_name("2.0.0", "windows", "x86_64").unwrap(),
        "melo-v2.0.0-windows-amd64.zip"
    );
    assert!(platform_asset_name("2.0.0", "macos", "x86_64").is_err());

    let raw = "https://github.com/mudssky/melo/releases/download/v2.0.0/SHA256SUMS.txt";
    assert_eq!(apply_mirror(raw, None), raw);
    assert_eq!(
        apply_mirror(raw, Some("https://gh-proxy.org/")),
        format!("https://gh-proxy.org/{raw}")
    );
}

#[test]
fn checksum_parsing_and_atomic_binary_replacement_work() {
    let payload = b"melo-binary-v2.0.1";
    let digest = sha256_hex(payload);
    let sums = format!(
        "{}  melo-v2.0.1-linux-amd64.tar.gz\n{} *melo-v2.0.1-windows-amd64.zip\n",
        digest,
        "a".repeat(64)
    );
    assert_eq!(
        parse_checksum_for_asset(&sums, "melo-v2.0.1-linux-amd64.tar.gz").as_deref(),
        Some(digest.as_str())
    );
    assert_eq!(
        parse_checksum_for_asset(&sums, "melo-v2.0.1-windows-amd64.zip").as_deref(),
        Some("a".repeat(64).as_str())
    );
    assert!(parse_checksum_for_asset(&sums, "missing.tar.gz").is_none());

    let tmp = TempDir::new().unwrap();
    let src = tmp.path().join("melo.new.src");
    let dest = tmp.path().join("bin").join("melo");
    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
    std::fs::write(&dest, b"old-version").unwrap();
    std::fs::write(&src, payload).unwrap();

    replace_binary_atomically(&src, &dest).expect("atomic swap");
    assert_eq!(std::fs::read(&dest).unwrap(), payload);
}
