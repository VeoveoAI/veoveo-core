use veoveo_types::Sha384Digest;

#[test]
fn fixed_size_digest_bytes_keep_every_byte_and_round_trip() {
    let digest = Sha384Digest::from_bytes(std::array::from_fn(|index| index as u8));
    let hex: String = (0..48u8).map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(digest.as_str(), format!("sha384:{hex}"));
    assert_eq!(Sha384Digest::parse(digest.as_str()).unwrap(), digest);
    assert_eq!(
        serde_json::from_value::<Sha384Digest>(serde_json::to_value(&digest).unwrap()).unwrap(),
        digest
    );
}

#[test]
fn sha384_digest_accepts_only_the_canonical_prefixed_lowercase_shape() {
    for invalid in [
        "a".repeat(96),
        format!("sha256:{}", "a".repeat(96)),
        format!("sha384:{}", "A".repeat(96)),
        format!("sha384:{}", "a".repeat(64)),
        format!("sha384:{}", "a".repeat(97)),
    ] {
        assert!(Sha384Digest::parse(invalid).is_err());
    }
    let schema = serde_json::to_value(schemars::schema_for!(Sha384Digest)).unwrap();
    assert_eq!(schema["pattern"], "^sha384:[0-9a-f]{96}$");
}
