use iri_string::types::IriStr;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt};
use veoveo_types::Sha384Digest;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected a bounded absolute IRI")]
pub struct IdentityError;

// The lexical form is shared, but substituting one identity kind for another
// would conflate an entity, its classification and its use in a composition.
macro_rules! iri_identity {
    ($($name:ident),+ $(,)?) => { $(
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);
        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self, IdentityError> {
                let value = value.into();
                if value.len() > 4096 || IriStr::new(&value).is_err() {
                    return Err(IdentityError);
                }
                Ok(Self(value))
            }
            pub fn as_str(&self) -> &str { &self.0 }
        }
        impl TryFrom<String> for $name {
            type Error = IdentityError;
            fn try_from(value: String) -> Result<Self, IdentityError> { Self::new(value) }
        }
        impl From<$name> for String {
            fn from(value: $name) -> Self { value.0 }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.0) }
        }
    )+ };
}
iri_identity!(
    ScopeId,
    SourceId,
    TypeId,
    EntityId,
    InstanceId,
    ParticipantId,
    RelationshipId,
    FactId,
    CapabilityId
);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("expected a nonempty bounded name without whitespace or control characters")]
pub struct NameError;

/// An exact native revision identifier supplied by the source adapter. The
/// adapter establishes that the identifier denotes an immutable revision.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RevisionId(String);

impl RevisionId {
    pub fn new(value: impl Into<String>) -> Result<Self, NameError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > 512
            || value.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(NameError);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for RevisionId {
    type Error = NameError;
    fn try_from(value: String) -> Result<Self, NameError> {
        Self::new(value)
    }
}
impl From<RevisionId> for String {
    fn from(value: RevisionId) -> Self {
        value.0
    }
}

/// A local alias, independent of its qualified IRI and declaring scope.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LocalName(String);
impl LocalName {
    pub fn new(value: impl Into<String>) -> Result<Self, NameError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > 128
            || value.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(NameError);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for LocalName {
    type Error = NameError;
    fn try_from(value: String) -> Result<Self, NameError> {
        Self::new(value)
    }
}
impl From<LocalName> for String {
    fn from(value: LocalName) -> Self {
        value.0
    }
}
impl fmt::Display for LocalName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceRevision {
    pub source: SourceId,
    pub revision: RevisionId,
}

/// A declaration's exact logical source and expected byte digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourcePin {
    pub revision: SourceRevision,
    pub digest: Sha384Digest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopePin {
    pub scope: ScopeId,
    pub source: SourcePin,
}

#[derive(Debug, Clone)]
pub struct SourceBytes<'a> {
    pub pin: ScopePin,
    pub bytes: &'a [u8],
    /// Actual identities from the trusted source reader. A direct read includes
    /// its logical revision here; a composed read preserves its contributors.
    pub contributors: BTreeSet<SourceRevision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedPin {
    pub pin: ScopePin,
    pub contributors: BTreeSet<SourceRevision>,
}
