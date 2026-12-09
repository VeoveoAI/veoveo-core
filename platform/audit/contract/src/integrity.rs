//! Signed block identities. Each partition numbers its blocks and its sealed records
//! from one without gaps. Counters are decimal strings on the wire, so JCS never rounds
//! one through an IEEE-754 JSON number.
use crate::{AuditPartition, AuditRecordId};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};
use veoveo_types::Sha384Digest;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid audit integrity value")]
pub struct AuditIntegrityValueError;
fn check_counter(value: u64, minimum: u64) -> Result<(), AuditIntegrityValueError> {
    if !(minimum..=i64::MAX as u64).contains(&value) {
        return Err(AuditIntegrityValueError);
    }
    Ok(())
}
fn parse_counter(value: &str) -> Result<u64, AuditIntegrityValueError> {
    let number = value.parse::<u64>().map_err(|_| AuditIntegrityValueError)?;
    if number.to_string() != value {
        return Err(AuditIntegrityValueError);
    }
    Ok(number)
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
pub struct AuditBlockSequence(u64);
impl AuditBlockSequence {
    pub fn new(value: u64) -> Result<Self, AuditIntegrityValueError> {
        check_counter(value, 1)?;
        Ok(Self(value))
    }
    pub fn get(self) -> u64 {
        self.0
    }
}
impl FromStr for AuditBlockSequence {
    type Err = AuditIntegrityValueError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let number = parse_counter(value)?;
        Self::new(number)
    }
}
impl TryFrom<String> for AuditBlockSequence {
    type Error = AuditIntegrityValueError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}
impl From<AuditBlockSequence> for String {
    fn from(value: AuditBlockSequence) -> String {
        value.0.to_string()
    }
}
impl fmt::Display for AuditBlockSequence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A sealed record's place in its partition: the first sealed record is 1 and each
/// later one follows the previous without a gap, in commit order.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(try_from = "String", into = "String")]
pub struct AuditPosition(u64);
impl AuditPosition {
    pub fn new(value: u64) -> Result<Self, AuditIntegrityValueError> {
        check_counter(value, 1)?;
        Ok(Self(value))
    }
    pub fn get(self) -> u64 {
        self.0
    }
    /// The next position, or an error once the counter is exhausted.
    pub fn next(self) -> Result<Self, AuditIntegrityValueError> {
        Self::new(self.0.checked_add(1).ok_or(AuditIntegrityValueError)?)
    }
}
impl FromStr for AuditPosition {
    type Err = AuditIntegrityValueError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let number = parse_counter(value)?;
        Self::new(number)
    }
}
impl TryFrom<String> for AuditPosition {
    type Error = AuditIntegrityValueError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}
impl From<AuditPosition> for String {
    fn from(value: AuditPosition) -> String {
        value.0.to_string()
    }
}
impl fmt::Display for AuditPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuditBlockMember {
    pub id: AuditRecordId,
    pub position: AuditPosition,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum AuditBlockFormat {
    #[serde(rename = "https://veoveo.ai/formats/audit-seal")]
    AuditSeal,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuditBlockHead {
    pub format: AuditBlockFormat,
    pub partition: AuditPartition,
    pub sequence: AuditBlockSequence,
    pub first_position: AuditPosition,
    pub last_position: AuditPosition,
    pub members: Vec<AuditBlockMember>,
    pub root: Sha384Digest,
    pub previous: Option<Sha384Digest>,
    /// SHA-384 of the raw ML-DSA-87 public key identifies a dedicated audit key.
    pub key_id: Sha384Digest,
    pub sealed_at: DateTime<Utc>,
}

/// An ML-DSA-87 signature (FIPS 204) has exactly 4,627 bytes, represented as lowercase
/// hex in JSON.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
pub struct AuditSignature(String);
impl AuditSignature {
    pub const LEN: usize = 4627;
    pub fn from_bytes(value: &[u8; Self::LEN]) -> Self {
        use fmt::Write;
        let mut hex = String::with_capacity(Self::LEN * 2);
        for byte in value {
            write!(hex, "{byte:02x}").expect("String write");
        }
        Self(hex)
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        (0..Self::LEN)
            .map(|index| {
                u8::from_str_radix(&self.0[index * 2..index * 2 + 2], 16).expect("checked hex")
            })
            .collect()
    }
}
impl fmt::Debug for AuditSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("AuditSignature").field(&self.0).finish()
    }
}
impl TryFrom<String> for AuditSignature {
    type Error = AuditIntegrityValueError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() != Self::LEN * 2
            || !value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(AuditIntegrityValueError);
        }
        Ok(Self(value))
    }
}
impl From<AuditSignature> for String {
    fn from(value: AuditSignature) -> String {
        value.0
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuditBlock {
    pub head: AuditBlockHead,
    pub head_hash: Sha384Digest,
    pub signature: AuditSignature,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuditCheckpoint {
    pub partition: AuditPartition,
    pub sequence: AuditBlockSequence,
    pub head_hash: Sha384Digest,
    pub last_position: AuditPosition,
}
impl AuditBlock {
    pub fn checkpoint(&self) -> AuditCheckpoint {
        AuditCheckpoint {
            partition: self.head.partition.clone(),
            sequence: self.head.sequence,
            head_hash: self.head_hash.clone(),
            last_position: self.head.last_position,
        }
    }
}

#[cfg(test)]
mod counter_tests {
    use super::*;
    #[test]
    fn decimal_counters_preserve_admission_and_string_wire() {
        assert!(AuditBlockSequence::new(0).is_err());
        assert!(AuditPosition::new(0).is_err());
        assert_eq!(AuditPosition::new(41).unwrap().next().unwrap().get(), 42);
        assert!(AuditPosition::new(i64::MAX as u64).unwrap().next().is_err());
        for value in [1, 117300000000000001, i64::MAX as u64] {
            let block = AuditBlockSequence::new(value).unwrap();
            let stamp = AuditPosition::new(value).unwrap();
            let expected = value.to_string();
            assert_eq!(block.to_string(), expected);
            assert_eq!(
                serde_json::to_value(block).unwrap(),
                serde_json::Value::String(expected.clone())
            );
            assert_eq!(
                serde_json::to_value(stamp).unwrap(),
                serde_json::Value::String(expected.clone())
            );
            assert_eq!(block.serialize(BinaryStringProbe).unwrap(), expected);
            assert_eq!(stamp.serialize(BinaryStringProbe).unwrap(), expected);
            assert_eq!(
                serde_json::from_value::<AuditPosition>(serde_json::Value::String(expected))
                    .unwrap(),
                stamp
            );
        }
        for invalid in ["", "+1", "01", " 1", "1 ", "-1", "9223372036854775808"] {
            assert!(
                invalid.parse::<AuditBlockSequence>().is_err(),
                "{invalid:?}"
            );
            assert!(invalid.parse::<AuditPosition>().is_err(), "{invalid:?}");
        }
        assert!(AuditBlockSequence::new(i64::MAX as u64 + 1).is_err());
        assert!(serde_json::from_str::<AuditPosition>("1").is_err());
    }
    struct BinaryStringProbe;
    impl serde::Serializer for BinaryStringProbe {
        type Ok = String;
        type Error = serde::de::value::Error;
        type SerializeSeq = serde::ser::Impossible<Self::Ok, Self::Error>;
        type SerializeTuple = serde::ser::Impossible<Self::Ok, Self::Error>;
        type SerializeTupleStruct = serde::ser::Impossible<Self::Ok, Self::Error>;
        type SerializeTupleVariant = serde::ser::Impossible<Self::Ok, Self::Error>;
        type SerializeMap = serde::ser::Impossible<Self::Ok, Self::Error>;
        type SerializeStruct = serde::ser::Impossible<Self::Ok, Self::Error>;
        type SerializeStructVariant = serde::ser::Impossible<Self::Ok, Self::Error>;
        fn is_human_readable(&self) -> bool {
            false
        }
        fn serialize_str(self, value: &str) -> Result<Self::Ok, Self::Error> {
            Ok(value.to_owned())
        }
        fn serialize_bool(self, _: bool) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_i8(self, _: i8) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_i16(self, _: i16) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_i32(self, _: i32) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_i64(self, _: i64) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_i128(self, _: i128) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_u8(self, _: u8) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_u16(self, _: u16) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_u32(self, _: u32) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_u64(self, _: u64) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_u128(self, _: u128) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_f32(self, _: f32) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_f64(self, _: f64) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_char(self, _: char) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_bytes(self, _: &[u8]) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_unit_struct(self, _: &'static str) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_unit_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
        ) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStruct, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStructVariant, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_some<T: serde::Serialize + ?Sized>(
            self,
            _: &T,
        ) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_newtype_struct<T: serde::Serialize + ?Sized>(
            self,
            _: &'static str,
            _: &T,
        ) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
        fn serialize_newtype_variant<T: serde::Serialize + ?Sized>(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: &T,
        ) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected binary string"))
        }
    }
}
