use crate::*;
use rhai::{AST, Engine, Module, Scope, module_resolvers::StaticModuleResolver};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha384};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU32,
};
use veoveo_types::Sha384Digest;

pub(crate) fn digest(bytes: &[u8]) -> Sha384Digest {
    Sha384Digest::from_bytes(Sha384::digest(bytes).into())
}

pub struct ModuleSource<'a> {
    pub pin: ModulePin,
    pub bytes: &'a [u8],
}

#[derive(Debug, thiserror::Error)]
pub enum ModuleError {
    #[error("invalid or duplicate pinned module source")]
    Invalid,
    #[error("module closure exceeds its {0} bound")]
    Limit(&'static str),
    #[error("missing pinned module {0}")]
    Missing(String),
    #[error("cyclic module import of {0}")]
    Cycle(String),
    #[error("module bytes differ from the pin for {0}")]
    DigestMismatch(String),
    #[error("invalid UTF-8 in module {0}")]
    Utf8(String),
    #[error("module {module} could not be validated: {diagnostic}")]
    Validation {
        module: String,
        diagnostic: Diagnostic,
    },
    #[error("module {module} could not initialize: {message}")]
    Admission { module: String, message: String },
    #[error("script and prepared module closures differ")]
    ClosureMismatch,
    #[error(transparent)]
    Profile(#[from] ProfileError),
}

struct PreparedModule {
    pin: ModulePin,
    ast: AST,
    program: crate::validation::Program,
}

/// A checked module closure. It has only compiled, unevaluated ASTs and an
/// engine supplied by the native owner with pure module bindings.
pub struct PreparedModules {
    engine: Engine,
    modules: Vec<PreparedModule>,
    interfaces: ModuleInterfaces,
    limits: ModuleLimits,
}
impl PreparedModules {
    pub fn interfaces(&self) -> &ModuleInterfaces {
        &self.interfaces
    }
    pub fn pins(&self) -> &[ModulePin] {
        &self.interfaces.pins
    }
    /// Only admission initializes the checked modules, dependency first. The
    /// host must provide an effect-free module engine and enforce access before
    /// preparing a closure. No native application engine is used to initialize it.
    pub fn admit(mut self, script: &CheckedScript) -> Result<AdmittedModules, ModuleError> {
        if script.imports() != &self.interfaces.roots || script.module_pins != self.interfaces.pins
        {
            return Err(ModuleError::ClosureMismatch);
        }
        let mut resolver = StaticModuleResolver::new();
        self.engine.set_module_resolver(resolver.clone());
        self.engine.set_max_modules(
            usize::try_from(self.limits.count.get()).map_err(|_| ModuleError::Limit("count"))?,
        );
        for module in &self.modules {
            let evaluated = Module::eval_ast_as_new(Scope::new(), &module.ast, &self.engine)
                .map_err(|error| ModuleError::Admission {
                    module: module.pin.import_path.clone(),
                    message: error.to_string(),
                })?;
            resolver.insert(module.pin.import_path.as_str(), evaluated);
            self.engine.set_module_resolver(resolver.clone());
        }
        Ok(AdmittedModules {
            resolver,
            pins: self.interfaces.pins,
            limit: self.limits.count,
        })
    }
}

pub struct AdmittedModules {
    resolver: StaticModuleResolver,
    pins: Vec<ModulePin>,
    limit: NonZeroU32,
}
impl AdmittedModules {
    pub fn pins(&self) -> &[ModulePin] {
        &self.pins
    }
    /// Use the same explicit resolver in a native owner's admitted phase.
    pub fn install(&self, engine: &mut Engine) -> Result<(), ModuleError> {
        if engine.is_symbol_disabled("import") || !engine.is_symbol_disabled("eval") {
            return Err(ProfileError::Invalid.into());
        }
        engine.set_max_modules(
            usize::try_from(self.limit.get()).map_err(|_| ModuleError::Limit("count"))?,
        );
        engine.set_module_resolver(self.resolver.clone());
        Ok(())
    }
}

fn valid_name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 4096 && !value.chars().any(char::is_control)
}

enum Visit {
    Enter(String, usize),
    Leave(String),
}

/// Given the root's literal imports and the native reader's exact source pins,
/// compile and check its complete, finite module closure. No module is evaluated.
pub fn prepare_modules(
    phase: &Phase,
    mut pure_module_engine: Engine,
    roots: &BTreeSet<String>,
    sources: &[ModuleSource<'_>],
    limits: ModuleLimits,
) -> Result<PreparedModules, ModuleError> {
    if phase.dispatch != DynamicDispatch::Static {
        return Err(ProfileError::Invalid.into());
    }
    let interface = Interface::capture(phase, &pure_module_engine)?;
    let count_limit =
        usize::try_from(limits.count.get()).map_err(|_| ModuleError::Limit("count"))?;
    let byte_limit =
        usize::try_from(limits.bytes.get()).map_err(|_| ModuleError::Limit("bytes"))?;
    let depth_limit =
        usize::try_from(limits.depth.get()).map_err(|_| ModuleError::Limit("depth"))?;
    let source_limit =
        usize::try_from(phase.limits.source_bytes.get()).map_err(|_| ProfileError::Limit)?;
    let node_limit =
        usize::try_from(phase.limits.ast_nodes.get()).map_err(|_| ProfileError::Limit)?;
    if roots.len() > count_limit || sources.len() > count_limit {
        return Err(ModuleError::Limit("count"));
    }
    let mut supplied = BTreeMap::new();
    let mut identities = BTreeSet::new();
    for source in sources {
        let pin = &source.pin;
        if pin.validate().is_err()
            || supplied.insert(pin.import_path.clone(), source).is_some()
            || !identities.insert(pin.identity.clone())
        {
            return Err(ModuleError::Invalid);
        }
    }
    if !roots.is_empty() && pure_module_engine.is_symbol_disabled("import") {
        return Err(ProfileError::Invalid.into());
    }
    pure_module_engine.set_module_resolver(StaticModuleResolver::new());
    let mut pending: Vec<_> = roots
        .iter()
        .rev()
        .map(|path| Visit::Enter(path.clone(), 1))
        .collect();
    let mut active = BTreeSet::new();
    let mut heights = BTreeMap::<String, usize>::new();
    let mut compiled = BTreeMap::<String, PreparedModule>::new();
    let mut ordered = vec![];
    let mut total_bytes = 0usize;
    let mut signatures = BTreeMap::new();
    while let Some(visit) = pending.pop() {
        match visit {
            Visit::Enter(path, depth) => {
                if depth > depth_limit {
                    return Err(ModuleError::Limit("depth"));
                }
                if active.contains(&path) {
                    return Err(ModuleError::Cycle(path));
                }
                if let Some(height) = heights.get(&path) {
                    if depth
                        .checked_add(height - 1)
                        .is_none_or(|total| total > depth_limit)
                    {
                        return Err(ModuleError::Limit("depth"));
                    }
                    continue;
                }
                let source = supplied
                    .get(&path)
                    .ok_or_else(|| ModuleError::Missing(path.clone()))?;
                total_bytes = total_bytes
                    .checked_add(source.bytes.len())
                    .filter(|total| *total <= byte_limit)
                    .ok_or(ModuleError::Limit("bytes"))?;
                if digest(source.bytes) != source.pin.digest {
                    return Err(ModuleError::DigestMismatch(path));
                }
                let text = std::str::from_utf8(source.bytes)
                    .map_err(|_| ModuleError::Utf8(path.clone()))?;
                let validation = |diagnostic| ModuleError::Validation {
                    module: path.clone(),
                    diagnostic,
                };
                let mut ast =
                    crate::validation::compile_source(&mut pure_module_engine, source_limit, text)
                        .map_err(validation)?;
                ast.set_source(path.as_str());
                let program =
                    crate::validation::Program::inspect(&ast, node_limit).map_err(validation)?;
                let exports = ast
                    .iter_functions()
                    .filter(|function| function.access.is_public() && function.this_type.is_none())
                    .map(|function| Function::new(function.name, function.params.len()))
                    .collect();
                signatures.insert(path.clone(), exports);
                active.insert(path.clone());
                pending.push(Visit::Leave(path.clone()));
                for dependency in program.import_paths().iter().rev() {
                    pending.push(Visit::Enter(
                        dependency.clone(),
                        depth.checked_add(1).ok_or(ModuleError::Limit("depth"))?,
                    ));
                }
                compiled.insert(
                    path,
                    PreparedModule {
                        pin: source.pin.clone(),
                        ast,
                        program,
                    },
                );
            }
            Visit::Leave(path) => {
                let module = compiled.remove(&path).expect("compiled module");
                let height = module
                    .program
                    .import_paths()
                    .iter()
                    .map(|dependency| heights[dependency])
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or(ModuleError::Limit("depth"))?;
                heights.insert(path.clone(), height);
                active.remove(&path);
                ordered.push(module);
            }
        }
    }
    if ordered.len() != supplied.len() {
        return Err(ModuleError::Invalid);
    }
    let pins = ordered.iter().map(|module| module.pin.clone()).collect();
    let interfaces = ModuleInterfaces {
        signatures,
        roots: roots.clone(),
        pins,
    };
    for module in &ordered {
        module
            .program
            .check_module(phase, &interface, &interfaces)
            .map_err(|diagnostic| ModuleError::Validation {
                module: module.pin.import_path.clone(),
                diagnostic,
            })?;
    }
    Ok(PreparedModules {
        engine: pure_module_engine,
        modules: ordered,
        interfaces,
        limits,
    })
}

/// Normalize the engine's interface metadata for a stable digest. Native hash
/// table keys are implementation details and do not identify a signature.
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(object) => {
            let mut sorted = BTreeMap::new();
            for (key, value) in object {
                if matches!(key.as_str(), "baseHash" | "fullHash") {
                    continue;
                }
                let mut value = canonical(value);
                if matches!(key.as_str(), "functions" | "customTypes")
                    && let Value::Array(entries) = &mut value
                {
                    entries.sort_by_cached_key(Value::to_string);
                }
                sorted.insert(key, value);
            }
            Value::Object(sorted.into_iter().collect())
        }
        Value::Array(values) => Value::Array(values.into_iter().map(canonical).collect()),
        other => other,
    }
}

pub(crate) fn interface_digest(
    interfaces: &BTreeMap<String, Interface>,
) -> Result<Sha384Digest, ProfileError> {
    let values=interfaces.iter().map(|(name,interface)|(name,serde_json::json!({"calls":interface.calls,"metadata":canonical(interface.metadata.clone())}))).collect::<BTreeMap<_,_>>();
    let bytes =
        serde_json::to_vec(&values).map_err(|error| ProfileError::Metadata(error.to_string()))?;
    Ok(digest(&bytes))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScriptReceipt {
    pub engine_revision: String,
    pub profile: Profile,
    pub interface_digest: Sha384Digest,
    pub source_digest: Sha384Digest,
    pub modules: Vec<ModulePin>,
}
impl CheckedScript {
    /// The native owner supplies the actual engine revision from its build
    /// inputs. Every other field comes from the validation just performed.
    pub fn receipt(&self, engine_revision: &str) -> Result<ScriptReceipt, ProfileError> {
        if !valid_name(engine_revision) || engine_revision.chars().any(char::is_whitespace) {
            return Err(ProfileError::Invalid);
        }
        Ok(ScriptReceipt {
            engine_revision: engine_revision.to_owned(),
            profile: self.profile.clone(),
            interface_digest: self.interface_digest.clone(),
            source_digest: self.source_digest.clone(),
            modules: self.module_pins.clone(),
        })
    }
}
