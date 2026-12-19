//! Data-only pins and module closure bounds.
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
#[cfg(feature = "pins")]
use veoveo_types::Sha384Digest;

#[cfg(feature = "pins")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModulePin {
    /// The exact literal used in Rhai `import`. The resolver performs no I/O.
    pub import_path: String,
    /// The source owner's qualified identity and immutable native revision.
    pub identity: String,
    pub revision: String,
    pub digest: Sha384Digest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleLimits {
    pub count: NonZeroU32,
    pub bytes: NonZeroU32,
    pub depth: NonZeroU32,
}

#[cfg(feature = "pins")]
impl ModulePin {
    /// Check the bounded lexical identity, independently of resolving the
    /// actual immutable revision or admitting its source.
    pub fn validate(&self) -> Result<(), crate::ProfileError> {
        let valid = |value: &str| {
            !value.is_empty() && value.len() <= 4096 && !value.chars().any(char::is_control)
        };
        if !valid(&self.import_path)
            || !valid(&self.identity)
            || !valid(&self.revision)
            || !self.identity.contains([':', '/', '.'])
            || self.identity.chars().any(char::is_whitespace)
            || self.revision.chars().any(char::is_whitespace)
        {
            return Err(crate::ProfileError::Invalid);
        }
        Ok(())
    }
}
