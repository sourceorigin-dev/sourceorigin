//! Secrets, and digests against published test vectors.
use super::*;

/// Random secrets round-trip and reject malformed encodings without exposing bytes.
#[test]
fn secrets_round_trip() {
    let first = Secret::generate().expect("random");
    let second = Secret::generate().expect("random");
    assert_ne!(first.as_bytes(), second.as_bytes());
    assert_eq!(
        Secret::parse(&first.encoded()).expect("decode").as_bytes(),
        first.as_bytes()
    );
    assert_eq!(first.encoded().len(), 43);
    assert_eq!(first.digest(), Digest::sha256(first.as_bytes()));
    for value in ["", "short", "!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!"] {
        Secret::parse(value).expect_err("should be rejected");
    }
    Secret::parse(&(first.encoded() + "=")).expect_err("should be rejected");
    assert_eq!(format!("{first:?}"), "Secret(REDACTED)");
}

/// SHA-256 and HMAC match published test vectors.
#[test]
fn digests_match_vectors() {
    assert_eq!(
        Digest::sha256(b"abc").encoded(),
        "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
    );
    assert_eq!(
        Digest::hmac(&[0x0b; 20], b"Hi There").as_bytes(),
        &[
            0xb0, 0x34, 0x4c, 0x61, 0xd8, 0xdb, 0x38, 0x53, 0x5c, 0xa8, 0xaf, 0xce, 0xaf, 0x0b,
            0xf1, 0x2b, 0x88, 0x1d, 0xc2, 0x00, 0xc9, 0x83, 0x3d, 0xa7, 0x26, 0xe9, 0x37, 0x6c,
            0x2e, 0x32, 0xcf, 0xf7,
        ]
    );
    assert!(Digest::constant_time_eq(b"same", b"same"));
    assert!(!Digest::constant_time_eq(b"same", b"samp"));
    assert!(!Digest::constant_time_eq(b"same", b"short"));
    assert!(Digest::constant_time_eq(b"", b""));
}
