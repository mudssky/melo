use super::{
    default_true, image_extension_for_mime, now_rfc3339, percent_encode_component, sha256_hex,
    sniff_image_mime_and_ext,
};

#[test]
fn shared_util_helpers_match_expected_contracts() {
    assert!(default_true());
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"melo"),
        "7af62e490db9b76b964747347b44e7913e9b874d253d9d110ca9b5fcab1e23de"
    );
    assert_eq!(
        percent_encode_component("歌单 A/B_1-2.3~"),
        "%E6%AD%8C%E5%8D%95%20A%2FB_1-2.3~"
    );
    assert!(now_rfc3339().contains('T'));

    assert_eq!(
        sniff_image_mime_and_ext(&[0xFF, 0xD8, 0xFF, 0xE0], None),
        Some(("image/jpeg", "jpg"))
    );
    assert_eq!(
        sniff_image_mime_and_ext(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A], None),
        Some(("image/png", "png"))
    );
    assert_eq!(
        sniff_image_mime_and_ext(b"RIFF\x00\x00\x00\x00WEBP", None),
        Some(("image/webp", "webp"))
    );
    assert_eq!(
        sniff_image_mime_and_ext(b"unknown", Some("image/jpg")),
        Some(("image/jpeg", "jpg"))
    );
    assert_eq!(image_extension_for_mime("image/webp"), "webp");
    assert_eq!(image_extension_for_mime("application/octet-stream"), "bin");
}
