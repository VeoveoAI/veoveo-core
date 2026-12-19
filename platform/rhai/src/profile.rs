#[cfg(feature = "engine")]
use rhai::{Engine, module_resolvers::StaticModuleResolver};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::{NonZeroU32, NonZeroU64},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    pub source_bytes: NonZeroU32,
    pub operations: NonZeroU64,
    pub call_levels: NonZeroU32,
    pub expression_depth: NonZeroU32,
    pub function_expression_depth: NonZeroU32,
    pub array_items: NonZeroU32,
    pub map_entries: NonZeroU32,
    pub string_bytes: NonZeroU32,
    pub variables: NonZeroU32,
    pub functions: NonZeroU32,
    pub ast_nodes: NonZeroU32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ImportMode {
    Disabled,
    Pinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DynamicDispatch {
    /// Only statically named calls. No function pointers or computed targets.
    Static,
    /// The native owner has confined every possible dynamic target to this
    /// phase's actual engine. Static validation still checks known calls.
    NativeConfined,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Function {
    pub name: String,
    pub arity: usize,
}
impl Function {
    pub fn new(name: impl Into<String>, arity: usize) -> Self {
        Self {
            name: name.into(),
            arity,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Callable {
    /// Empty for a global function. Otherwise the actual qualified module path.
    pub namespace: String,
    pub function: Function,
}
impl Callable {
    pub fn global(name: impl Into<String>, arity: usize) -> Self {
        Self {
            namespace: String::new(),
            function: Function::new(name, arity),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EntryPoint {
    ScriptBody,
    Function { function: Function, optional: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Phase {
    pub limits: Limits,
    pub dispatch: DynamicDispatch,
    pub strict_map_properties: bool,
    pub entries: Vec<EntryPoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Effect {
    pub callable: Callable,
    pub phases: BTreeSet<String>,
}

/// A profile name is assigned by its native owner and qualified within that
/// owner's domain. Phase names are local to the profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub imports: ImportMode,
    pub phases: BTreeMap<String, Phase>,
    pub mutually_exclusive: Vec<BTreeSet<Function>>,
    /// Only callable host effects. The owner separately checks any effects
    /// represented by a script's returned value before applying them.
    pub effects: Vec<Effect>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    #[error("configured limit does not fit the Rhai engine")]
    Limit,
    #[error("phase engine bounds differ from their declared limits")]
    BoundsMismatch,
    #[error("profile has inconsistent phase, entry or effect declarations")]
    Invalid,
    #[error("engine metadata could not be read: {0}")]
    Metadata(String),
}

#[cfg(feature = "engine")]
fn native(value: NonZeroU32) -> Result<usize, ProfileError> {
    usize::try_from(value.get()).map_err(|_| ProfileError::Limit)
}

#[cfg(feature = "engine")]
impl Limits {
    /// Configure a native owner's existing engine without replacing its
    /// bindings or resolver. This is also used to narrow a budget by phase.
    pub fn apply(&self, engine: &mut Engine) -> Result<(), ProfileError> {
        engine
            .set_max_operations(self.operations.get())
            .set_max_call_levels(native(self.call_levels)?)
            .set_max_expr_depths(
                native(self.expression_depth)?,
                native(self.function_expression_depth)?,
            )
            .set_max_array_size(native(self.array_items)?)
            .set_max_map_size(native(self.map_entries)?)
            .set_max_string_size(native(self.string_bytes)?)
            .set_max_variables(native(self.variables)?)
            .set_max_functions(native(self.functions)?);
        Ok(())
    }
    pub(crate) fn matches(&self, engine: &Engine) -> Result<bool, ProfileError> {
        Ok(engine.max_operations() == self.operations.get()
            && engine.max_call_levels() == native(self.call_levels)?
            && engine.max_expr_depth() == native(self.expression_depth)?
            && engine.max_function_expr_depth() == native(self.function_expression_depth)?
            && engine.max_array_size() == native(self.array_items)?
            && engine.max_map_size() == native(self.map_entries)?
            && engine.max_string_size() == native(self.string_bytes)?
            && engine.max_variables() == native(self.variables)?
            && engine.max_functions() == native(self.functions)?)
    }
}

#[cfg(feature = "engine")]
impl Phase {
    /// A fresh engine with no external output or implicit module resolution.
    /// The embedding host registers its own phase's native bindings afterwards.
    pub fn engine(&self, imports: ImportMode) -> Result<Engine, ProfileError> {
        let mut engine = Engine::new();
        engine.set_module_resolver(StaticModuleResolver::new());
        self.configure_existing(&mut engine, imports)?;
        Ok(engine)
    }

    /// Adopt the shared bounds and evaluation policy without replacing an
    /// existing native resolver or installed bindings.
    pub fn configure_existing(
        &self,
        engine: &mut Engine,
        imports: ImportMode,
    ) -> Result<(), ProfileError> {
        self.limits.apply(engine)?;
        engine
            .set_fail_on_invalid_map_property(self.strict_map_properties)
            .disable_symbol("eval")
            .on_print(|_| {})
            .on_debug(|_, _, _| {});
        if imports == ImportMode::Disabled {
            engine.disable_symbol("import");
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Profile {
    pub fn validate(&self) -> Result<(), ProfileError> {
        if !valid_name(&self.name) || !self.name.contains(['.', ':', '/']) || self.phases.is_empty()
        {
            return Err(ProfileError::Invalid);
        }
        let mut all_functions = BTreeSet::new();
        for (name, phase) in &self.phases {
            if !valid_name(name) || phase.entries.is_empty() {
                return Err(ProfileError::Invalid);
            }
            let mut entries = BTreeSet::new();
            let mut body = false;
            for entry in &phase.entries {
                match entry {
                    EntryPoint::ScriptBody => {
                        if body {
                            return Err(ProfileError::Invalid);
                        }
                        body = true;
                    }
                    EntryPoint::Function { function, .. } => {
                        if !valid_name(&function.name) || !entries.insert(function.clone()) {
                            return Err(ProfileError::Invalid);
                        }
                        all_functions.insert(function.clone());
                    }
                }
            }
        }
        if self
            .mutually_exclusive
            .iter()
            .any(|group| group.len() < 2 || !group.is_subset(&all_functions))
        {
            return Err(ProfileError::Invalid);
        }
        let mut effects = BTreeSet::new();
        for effect in &self.effects {
            if !valid_name(&effect.callable.function.name)
                || !effects.insert(&effect.callable)
                || effect.phases.is_empty()
                || effect
                    .phases
                    .iter()
                    .any(|name| !self.phases.contains_key(name))
            {
                return Err(ProfileError::Invalid);
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticStage {
    Profile,
    Compile,
    EntryPoint,
    Static,
    Import,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[error("{message}")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Diagnostic {
    pub stage: DiagnosticStage,
    pub phase: Option<String>,
    pub message: String,
    pub line: Option<usize>,
    pub column: Option<usize>,
}
