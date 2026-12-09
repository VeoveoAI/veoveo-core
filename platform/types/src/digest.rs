use std::fmt;

use schemars::{Schema, SchemaGenerator};

const SHA256_PREFIX: &str = "sha256:";
const SHA256_HEX_LENGTH: usize = 64;

/// Canonical SHA-256 digest used by cross-server provenance contracts.
#[veoveo_types::id(prefixed(DigestIds, "sha256:"))]
pub struct Sha256Digest(String);

impl Sha256Digest {
    /// Preserve the fixed-size output of a SHA-256 implementation without reparsing text.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        use fmt::Write as _;
        let mut value = String::with_capacity(SHA256_PREFIX.len() + SHA256_HEX_LENGTH);
        value.push_str(SHA256_PREFIX);
        for byte in bytes {
            write!(value, "{byte:02x}").expect("writing to a String is infallible");
        }
        Self(value)
    }

    pub fn from_hex(hex: impl AsRef<str>) -> Result<Self, Sha256DigestError> {
        Self::parse(format!("{SHA256_PREFIX}{}", hex.as_ref()))
    }

    pub fn hex(&self) -> &str {
        self.0
            .strip_prefix(SHA256_PREFIX)
            .expect("a Sha256Digest always has its canonical prefix")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("expected sha256: followed by 64 lowercase hexadecimal digits")]
pub struct Sha256DigestError;

#[doc(hidden)]
pub struct DigestIds;
impl crate::IdProfile for DigestIds {
    type Error = Sha256DigestError;
    const PROFILE: crate::IdProfileSpec<Self::Error> = crate::IdProfileSpec::hex(
        crate::HexGrammar {
            length: SHA256_HEX_LENGTH,
            case: crate::HexCase::Lower,
            nonzero: false,
        },
        |_, _, _| Sha256DigestError,
    )
    .owner_schema(digest_schema, true);
}
fn digest_schema(_: &mut SchemaGenerator, _: crate::IdMetadata) -> Schema {
    schemars::json_schema!({
        "type": "string",
        "pattern": "^sha256:[0-9a-f]{64}$"
    })
}

const SHA384_PREFIX: &str = "sha384:";
const SHA384_HEX_LENGTH: usize = 96;

/// Canonical SHA-384 digest, the hash of the architecture's cryptography profile.
#[veoveo_types::id(prefixed(Sha384DigestIds, "sha384:"))]
pub struct Sha384Digest(String);

impl Sha384Digest {
    /// Preserve the fixed-size output of a SHA-384 implementation without reparsing text.
    pub fn from_bytes(bytes: [u8; 48]) -> Self {
        use fmt::Write as _;
        let mut value = String::with_capacity(SHA384_PREFIX.len() + SHA384_HEX_LENGTH);
        value.push_str(SHA384_PREFIX);
        for byte in bytes {
            write!(value, "{byte:02x}").expect("writing to a String is infallible");
        }
        Self(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("expected sha384: followed by 96 lowercase hexadecimal digits")]
pub struct Sha384DigestError;

#[doc(hidden)]
pub struct Sha384DigestIds;
impl crate::IdProfile for Sha384DigestIds {
    type Error = Sha384DigestError;
    const PROFILE: crate::IdProfileSpec<Self::Error> = crate::IdProfileSpec::hex(
        crate::HexGrammar {
            length: SHA384_HEX_LENGTH,
            case: crate::HexCase::Lower,
            nonzero: false,
        },
        |_, _, _| Sha384DigestError,
    )
    .owner_schema(sha384_digest_schema, true);
}
fn sha384_digest_schema(_: &mut SchemaGenerator, _: crate::IdMetadata) -> Schema {
    schemars::json_schema!({
        "type": "string",
        "pattern": "^sha384:[0-9a-f]{96}$"
    })
}
