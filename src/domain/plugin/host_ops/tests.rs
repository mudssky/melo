use std::io::Write;

use base64::Engine as _;
use cbc::cipher::BlockModeEncrypt;
use cbc::cipher::block_padding::Pkcs7;
use des::TdesEde3;
use ecb::cipher::KeyInit;
use flate2::Compression;
use flate2::write::{GzEncoder, ZlibEncoder};

use super::{
    dispatch_codec_op, dispatch_crypto_op, encode_hex, legacy_le32_tdes_encrypt_ecb_for_test,
};

#[test]
fn hash_and_hmac_vectors_match_standard() {
    assert_eq!(
        dispatch_crypto_op("md5", r#"{"input":"hello"}"#).unwrap(),
        "5d41402abc4b2a76b9719d911017c592"
    );
    assert_eq!(
        dispatch_crypto_op("sha1", r#"{"input":"hello"}"#).unwrap(),
        "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d"
    );
    assert_eq!(
        dispatch_crypto_op("sha256", r#"{"input":"hello"}"#).unwrap(),
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    );
    assert_eq!(
        dispatch_crypto_op(
            "hmacSha256",
            r#"{"key":"secret","data":"message","output_encoding":"hex"}"#
        )
        .unwrap(),
        "8b5f48702995c1598c573db1e21866a9b825d4a794d169d7060a03605796360b"
    );
}

#[test]
fn aes_ecb_and_cbc_roundtrip() {
    let ct_ecb = dispatch_crypto_op(
        "aesEncrypt",
        r#"{"mode":"ecb","data":"melo-plugin-test","key":"e82ckenh8dichen8","output_encoding":"hex"}"#,
    )
    .unwrap();
    let pt_ecb = dispatch_crypto_op(
        "aesDecrypt",
        &serde_json::json!({
            "mode": "ecb",
            "data": ct_ecb,
            "data_encoding": "hex",
            "key": "e82ckenh8dichen8",
            "output_encoding": "utf8",
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(pt_ecb, "melo-plugin-test");

    let ct_cbc = dispatch_crypto_op(
        "aesEncrypt",
        r#"{"mode":"cbc","data":"hello-cbc","key":"0123456789abcdef","iv":"abcdef0123456789","output_encoding":"base64"}"#,
    )
    .unwrap();
    let pt_cbc = dispatch_crypto_op(
        "aesDecrypt",
        &serde_json::json!({
            "mode": "cbc",
            "data": ct_cbc,
            "data_encoding": "base64",
            "key": "0123456789abcdef",
            "iv": "abcdef0123456789",
            "output_encoding": "utf8",
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(pt_cbc, "hello-cbc");
}

#[test]
fn des3_standard_and_qq_qrc_variants_roundtrip() {
    let key = b"12345678abcdefgh87654321";
    let ct = ecb::Encryptor::<TdesEde3>::new_from_slice(key)
        .unwrap()
        .encrypt_padded_vec::<Pkcs7>(b"hello-3des");
    let pt = dispatch_crypto_op(
        "des3Decrypt",
        &serde_json::json!({
            "data": encode_hex(&ct),
            "key": "12345678abcdefgh87654321",
            "mode": "ecb",
            "variant": "standard",
            "padding": "pkcs7",
            "data_encoding": "hex",
            "output_encoding": "utf8",
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(pt, "hello-3des");

    let plain_block = b"0123456789abcdef";
    let qrc_ct = legacy_le32_tdes_encrypt_ecb_for_test(plain_block, key);
    let qrc_pt = dispatch_crypto_op(
        "des3Decrypt",
        &serde_json::json!({
            "data": encode_hex(&qrc_ct),
            "key": "12345678abcdefgh87654321",
            "mode": "ecb",
            "variant": "qq_qrc",
            "data_encoding": "hex",
            "output_encoding": "utf8",
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(qrc_pt, "0123456789abcdef");
}

#[test]
fn codec_base64_zlib_gzip_and_random_work() {
    let b64 = dispatch_codec_op("base64Encode", r#"{"input":"晴天"}"#).unwrap();
    assert_eq!(
        dispatch_codec_op(
            "base64Decode",
            &serde_json::json!({ "input": b64 }).to_string()
        )
        .unwrap(),
        "晴天"
    );

    let mut zlib_enc = ZlibEncoder::new(Vec::new(), Compression::default());
    zlib_enc.write_all(b"[0,1000](0,500,0)hello").unwrap();
    let zlib_b64 = base64::engine::general_purpose::STANDARD.encode(zlib_enc.finish().unwrap());
    assert_eq!(
        dispatch_codec_op(
            "zlibInflate",
            &serde_json::json!({ "input": zlib_b64, "input_encoding": "base64" }).to_string()
        )
        .unwrap(),
        "[0,1000](0,500,0)hello"
    );

    let mut gz_enc = GzEncoder::new(Vec::new(), Compression::default());
    gz_enc.write_all(b"gzip-lyrics-payload").unwrap();
    let gz_b64 = base64::engine::general_purpose::STANDARD.encode(gz_enc.finish().unwrap());
    assert_eq!(
        dispatch_codec_op(
            "gzipDecompress",
            &serde_json::json!({ "input": gz_b64, "input_encoding": "base64" }).to_string()
        )
        .unwrap(),
        "gzip-lyrics-payload"
    );

    let rand_hex = dispatch_crypto_op("randomHex", r#"{"bytes":16}"#).unwrap();
    assert_eq!(rand_hex.len(), 32);
    let uid = dispatch_crypto_op("uuid", "{}").unwrap();
    assert_eq!(uid.len(), 36);
}
