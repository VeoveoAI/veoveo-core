//! Bounded embedded Rhai profiles and non-evaluating source checks.
//! Native owners install their own bindings and remain responsible for admission.
#[cfg(any(feature = "engine", feature = "schema"))]
mod metadata;
#[cfg(feature = "receipts")]
mod modules;
mod pins;
mod profile;
#[cfg(feature = "engine")]
mod validation;

#[cfg(any(feature = "engine", feature = "schema"))]
pub use metadata::binding_calls;
#[cfg(feature = "receipts")]
pub use modules::*;
pub use pins::*;
pub use profile::*;
#[cfg(feature = "engine")]
pub use validation::*;

/// The upstream Rhai version used to qualify the AST and metadata adapter.
/// An embedding owner records the actual revision selected by its lockfile.
pub const QUALIFIED_ENGINE_REVISION: &str = "1.27.0";
