//! Bounded in-process composition of explicitly imported, pinned definitions.
//! The host supplies authorized source bytes, authoring format and capabilities.
mod identity;
#[cfg(feature = "jsonld")]
mod jsonld;
mod model;
mod resolve;

pub use identity::*;
#[cfg(feature = "jsonld")]
pub use jsonld::{DefinitionGraphError, decode_definition};
pub use model::*;
pub use resolve::{Composition, compose};

use std::num::NonZeroUsize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompositionLimits {
    pub sources: NonZeroUsize,
    pub bytes: NonZeroUsize,
    pub depth: NonZeroUsize,
    pub declarations: NonZeroUsize,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompositionError {
    #[error("composition exceeds its {0} bound")]
    Limit(&'static str),
    #[error("duplicate source for scope {0}")]
    DuplicateSource(ScopeId),
    #[error("missing source for scope {0}")]
    MissingSource(ScopeId),
    #[error("source pin differs for scope {0}")]
    PinMismatch(ScopeId),
    #[error("source bytes differ for scope {0}")]
    DigestMismatch(ScopeId),
    #[error("source reader supplied no contributor for scope {0}")]
    MissingContributor(ScopeId),
    #[error("decoding scope {scope} failed: {message}")]
    Decode { scope: ScopeId, message: String },
    #[error("decoded declaration belongs to a different scope than {0}")]
    ScopeMismatch(ScopeId),
    #[error("cyclic scope import of {0}")]
    ImportCycle(ScopeId),
    #[error("duplicate import of {import} in {scope}")]
    DuplicateImport { scope: ScopeId, import: ScopeId },
    #[error("duplicate identifier {0}")]
    DuplicateIdentity(String),
    #[error("duplicate alias {alias} in {scope}")]
    DuplicateAlias { scope: ScopeId, alias: LocalName },
    #[error("unknown or inaccessible reference in {0}")]
    ReferenceUnavailable(ScopeId),
    #[error("ambiguous alias {alias} in {scope}")]
    Ambiguous { scope: ScopeId, alias: LocalName },
    #[error("ambiguous entity or instance identity {0}")]
    AmbiguousParticipant(ParticipantId),
    #[error("cyclic subtype declarations")]
    SubtypeCycle,
    #[error("entity {0} has no type")]
    UntypedEntity(EntityId),
    #[error("relationship {0} has invalid role declarations")]
    InvalidRoles(RelationshipId),
    #[error("fact {0} has invalid role assignments")]
    InvalidFact(FactId),
    #[error("fact {fact} repeats a declared key of relationship {relationship}")]
    DuplicateRelationshipKey {
        relationship: RelationshipId,
        fact: FactId,
    },
    #[error("required capability {capability} is unavailable in {scope}")]
    MissingCapability {
        scope: ScopeId,
        capability: CapabilityId,
    },
}
