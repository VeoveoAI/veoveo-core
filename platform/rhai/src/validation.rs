use crate::*;
use rhai::{AST, ASTNode, Engine, Expr, FnCallExpr, OptimizationLevel, Position, Stmt};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The actual phase engine interface captured from native Rhai metadata.
/// Overload selection by runtime argument type remains a runtime check.
#[derive(Debug, Clone)]
pub struct Interface {
    pub(crate) limits: Limits,
    pub(crate) calls: BTreeSet<Callable>,
    pub(crate) metadata: Value,
    strict_map_properties: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    #[serde(default)]
    functions: Vec<MetadataFunction>,
    #[serde(default)]
    modules: BTreeMap<String, Metadata>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MetadataFunction {
    name: String,
    num_params: usize,
    access: String,
}

fn collect_calls(namespace: &str, metadata: Metadata, calls: &mut BTreeSet<Callable>) {
    for function in metadata.functions {
        if function.access.eq_ignore_ascii_case("public") {
            calls.insert(Callable {
                namespace: namespace.to_owned(),
                function: Function::new(function.name, function.num_params),
            });
        }
    }
    for (name, module) in metadata.modules {
        let nested = if namespace.is_empty() {
            name
        } else {
            format!("{namespace}::{name}")
        };
        collect_calls(&nested, module, calls);
    }
}

impl Interface {
    pub fn capture(phase: &Phase, engine: &Engine) -> Result<Self, ProfileError> {
        if !phase.limits.matches(engine)?
            || phase.strict_map_properties != engine.fail_on_invalid_map_property()
            || !engine.is_symbol_disabled("eval")
        {
            return Err(ProfileError::BoundsMismatch);
        }
        let full = engine
            .gen_fn_metadata_to_json(true)
            .map_err(|error| ProfileError::Metadata(error.to_string()))?;
        let native = engine
            .gen_fn_metadata_to_json(false)
            .map_err(|error| ProfileError::Metadata(error.to_string()))?;
        let mut calls = BTreeSet::new();
        collect_calls(
            "",
            serde_json::from_str(&full)
                .map_err(|error| ProfileError::Metadata(error.to_string()))?,
            &mut calls,
        );
        let metadata = serde_json::from_str(&native)
            .map_err(|error| ProfileError::Metadata(error.to_string()))?;
        Ok(Self {
            limits: phase.limits,
            calls,
            metadata,
            strict_map_properties: phase.strict_map_properties,
        })
    }
    pub fn limits(&self) -> Limits {
        self.limits
    }
    pub fn calls(&self) -> &BTreeSet<Callable> {
        &self.calls
    }
    pub fn metadata(&self) -> &Value {
        &self.metadata
    }
}

impl Diagnostic {
    pub(crate) fn at(
        stage: DiagnosticStage,
        phase: Option<&str>,
        pos: Position,
        message: impl Into<String>,
    ) -> Self {
        Self {
            stage,
            phase: phase.map(str::to_owned),
            message: message.into(),
            line: pos.line(),
            column: pos.position(),
        }
    }
    fn profile(error: ProfileError) -> Self {
        Self::at(
            DiagnosticStage::Profile,
            None,
            Position::NONE,
            error.to_string(),
        )
    }
}

/// Exact public signatures of explicitly supplied, statically imported modules.
/// A name denotes an admitted import path, not a filesystem lookup.
#[derive(Debug, Default, Clone)]
pub struct ModuleInterfaces {
    pub(crate) signatures: BTreeMap<String, BTreeSet<Function>>,
    #[cfg(feature = "receipts")]
    pub(crate) roots: BTreeSet<String>,
    #[cfg(feature = "receipts")]
    pub(crate) pins: Vec<ModulePin>,
}
impl ModuleInterfaces {
    pub fn empty() -> Self {
        Self::default()
    }
}

pub struct CheckedScript {
    ast: AST,
    imports: BTreeSet<String>,
    #[cfg(feature = "receipts")]
    pub(crate) source_digest: veoveo_types::Sha384Digest,
    #[cfg(feature = "receipts")]
    pub(crate) module_pins: Vec<ModulePin>,
    #[cfg(feature = "receipts")]
    pub(crate) profile: Profile,
    #[cfg(feature = "receipts")]
    pub(crate) interface_digest: veoveo_types::Sha384Digest,
}
impl CheckedScript {
    pub fn ast(&self) -> &AST {
        &self.ast
    }
    pub fn into_ast(self) -> AST {
        self.ast
    }
    pub fn imports(&self) -> &BTreeSet<String> {
        &self.imports
    }
}

/// Compile without evaluating source or executing imports. A separate native
/// engine remains responsible for admission and evaluation of checked values.
pub fn validate(
    profile: &Profile,
    compiler: &mut Engine,
    interfaces: &BTreeMap<String, Interface>,
    modules: &ModuleInterfaces,
    source: &str,
) -> Result<CheckedScript, Diagnostic> {
    check_interfaces(profile, interfaces).map_err(Diagnostic::profile)?;
    let ast = compile(profile, compiler, source)?;
    let program = Program::inspect(&ast, max_nodes(profile)?)?;
    if profile.imports == ImportMode::Disabled && !program.imports.is_empty() {
        return Err(Diagnostic::at(
            DiagnosticStage::Import,
            None,
            Position::NONE,
            "imports are disabled",
        ));
    }
    program.check_imports(modules)?;
    #[cfg(feature = "receipts")]
    if program.imports != modules.roots
        || profile.imports == ImportMode::Disabled && !modules.pins.is_empty()
    {
        return Err(Diagnostic::at(
            DiagnosticStage::Import,
            None,
            Position::NONE,
            "script imports differ from the prepared exact module closure",
        ));
    }
    program.check_entries(profile)?;
    program.check_known(interfaces, modules)?;
    for (name, phase) in &profile.phases {
        program.check_phase(name, phase, &interfaces[name], modules, &profile.effects)?;
    }
    Ok(CheckedScript {
        ast,
        imports: program.imports,
        #[cfg(feature = "receipts")]
        source_digest: crate::modules::digest(source.as_bytes()),
        #[cfg(feature = "receipts")]
        module_pins: modules.pins.clone(),
        #[cfg(feature = "receipts")]
        profile: profile.clone(),
        #[cfg(feature = "receipts")]
        interface_digest: crate::modules::interface_digest(interfaces)
            .map_err(Diagnostic::profile)?,
    })
}

pub(crate) fn check_interfaces(
    profile: &Profile,
    interfaces: &BTreeMap<String, Interface>,
) -> Result<(), ProfileError> {
    profile.validate()?;
    if interfaces.len() != profile.phases.len()
        || profile.phases.iter().any(|(name, phase)| {
            interfaces.get(name).is_none_or(|interface| {
                interface.limits != phase.limits
                    || interface.strict_map_properties != phase.strict_map_properties
            })
        })
    {
        return Err(ProfileError::BoundsMismatch);
    }
    for effect in &profile.effects {
        for (name, interface) in interfaces {
            if interface.calls.contains(&effect.callable) != effect.phases.contains(name) {
                return Err(ProfileError::Invalid);
            }
        }
    }
    Ok(())
}

fn max_nodes(profile: &Profile) -> Result<usize, Diagnostic> {
    profile
        .phases
        .values()
        .map(|phase| usize::try_from(phase.limits.ast_nodes.get()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Diagnostic::profile(ProfileError::Limit))?
        .into_iter()
        .min()
        .ok_or_else(|| Diagnostic::profile(ProfileError::Invalid))
}

pub(crate) fn compile_source(
    compiler: &mut Engine,
    max_bytes: usize,
    source: &str,
) -> Result<AST, Diagnostic> {
    if source.len() > max_bytes {
        return Err(Diagnostic::at(
            DiagnosticStage::Compile,
            None,
            Position::NONE,
            "source exceeds the profile byte limit",
        ));
    }
    let previous = compiler.optimization_level();
    compiler.set_optimization_level(OptimizationLevel::None);
    let result = compiler.compile(source);
    compiler.set_optimization_level(previous);
    result.map_err(|error| {
        Diagnostic::at(
            DiagnosticStage::Compile,
            None,
            error.position(),
            error.to_string(),
        )
    })
}

fn compile(profile: &Profile, compiler: &mut Engine, source: &str) -> Result<AST, Diagnostic> {
    let max = profile
        .phases
        .values()
        .map(|phase| usize::try_from(phase.limits.source_bytes.get()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Diagnostic::profile(ProfileError::Limit))?
        .into_iter()
        .min()
        .ok_or_else(|| Diagnostic::profile(ProfileError::Invalid))?;
    // The validation compiler is trusted host plumbing, but must itself be
    // bounded. The phase engines enforce their own narrower execution limits.
    if !compiler.is_symbol_disabled("eval")
        || !profile
            .phases
            .values()
            .any(|phase| phase.limits.matches(compiler).unwrap_or(false))
    {
        return Err(Diagnostic::profile(ProfileError::BoundsMismatch));
    }
    compile_source(compiler, max, source)
}

#[derive(Debug)]
enum SiteKind {
    Call {
        call: Callable,
        method: bool,
        implicit: bool,
    },
    Dynamic,
    Eval,
}
#[derive(Debug)]
struct Site {
    kind: SiteKind,
    position: Position,
}
#[derive(Debug, Default)]
struct Body {
    imports: BTreeMap<String, String>,
    sites: Vec<Site>,
}

fn record_call(body: &mut Body, call: &FnCallExpr, method: bool, position: Position) {
    if call.name.as_str() == "eval" {
        body.sites.push(Site {
            kind: SiteKind::Eval,
            position,
        });
        return;
    }
    if call.capture_parent_scope || matches!(call.name.as_str(), "Fn" | "call" | "curry") {
        body.sites.push(Site {
            kind: SiteKind::Dynamic,
            position,
        });
        if matches!(call.name.as_str(), "Fn" | "call" | "curry") {
            return;
        }
    }
    let arity = call.args.len() + usize::from(method);
    body.sites.push(Site {
        kind: SiteKind::Call {
            call: Callable {
                namespace: call.namespace.to_string(),
                function: Function::new(call.name.as_str(), arity),
            },
            method,
            implicit: call.is_operator_call(),
        },
        position,
    });
}
fn implicit(body: &mut Body, name: &str, arity: usize, position: Position) {
    body.sites.push(Site {
        kind: SiteKind::Call {
            call: Callable::global(name, arity),
            method: false,
            implicit: true,
        },
        position,
    });
}

fn walk(ast: &AST, count: &mut usize, max: usize) -> Result<Body, Diagnostic> {
    let mut body = Body::default();
    let mut issue = None;
    ast.walk(&mut |path| {
        if *count >= max {
            issue = Some(Diagnostic::at(
                DiagnosticStage::Static,
                None,
                Position::NONE,
                "AST exceeds the profile validation bound",
            ));
            return false;
        }
        *count += 1;
        match path.last() {
            Some(ASTNode::Stmt(Stmt::Import(import, pos))) => {
                if let Expr::StringConstant(name, _) = &import.0 {
                    let alias = import.1.as_str().to_owned();
                    if body.imports.insert(alias, name.to_string()).is_some() {
                        issue = Some(Diagnostic::at(
                            DiagnosticStage::Import,
                            None,
                            *pos,
                            "duplicate import alias",
                        ));
                        return false;
                    }
                } else {
                    issue = Some(Diagnostic::at(
                        DiagnosticStage::Import,
                        None,
                        *pos,
                        "imports require a literal pinned module path",
                    ));
                    return false;
                }
            }
            Some(ASTNode::Stmt(Stmt::FnCall(call, pos)))
            | Some(ASTNode::Expr(Expr::FnCall(call, pos))) => {
                record_call(&mut body, call, false, *pos)
            }
            Some(ASTNode::Expr(Expr::MethodCall(call, pos))) => {
                record_call(&mut body, call, true, *pos)
            }
            Some(ASTNode::Expr(Expr::DynamicConstant(value, pos))) if value.is_fnptr() => {
                body.sites.push(Site {
                    kind: SiteKind::Dynamic,
                    position: *pos,
                })
            }
            Some(ASTNode::Expr(Expr::Custom(_, pos))) => body.sites.push(Site {
                kind: SiteKind::Dynamic,
                position: *pos,
            }),
            Some(ASTNode::Expr(Expr::Property(property, pos))) => {
                implicit(&mut body, property.0.0.as_str(), 1, *pos);
                implicit(&mut body, property.1.0.as_str(), 2, *pos);
            }
            Some(ASTNode::Expr(Expr::Index(_, _, pos))) => {
                implicit(&mut body, "index$get$", 2, *pos);
                implicit(&mut body, "index$set$", 3, *pos);
            }
            Some(ASTNode::Stmt(Stmt::Assignment(operation))) => {
                if let Some((_, _, _, assign, _, operator)) = operation.0.get_op_assignment_info() {
                    implicit(&mut body, assign, 2, operation.0.position());
                    implicit(&mut body, operator, 2, operation.0.position());
                }
            }
            _ => (),
        }
        true
    });
    issue.map_or(Ok(body), Err)
}

struct CheckContext<'a> {
    name: Option<&'a str>,
    dispatch: DynamicDispatch,
    calls: &'a BTreeSet<Callable>,
    modules: &'a ModuleInterfaces,
    effects: &'a [Effect],
}

pub(crate) struct Program {
    body: Body,
    functions: BTreeMap<Function, Body>,
    named: BTreeSet<Function>,
    methods: BTreeSet<Function>,
    imports: BTreeSet<String>,
}
impl Program {
    pub(crate) fn inspect(ast: &AST, max: usize) -> Result<Self, Diagnostic> {
        let mut count = 0;
        let body = walk(&ast.clone_statements_only(), &mut count, max)?;
        let mut signatures = BTreeSet::new();
        let mut named = BTreeSet::new();
        let mut methods = BTreeSet::new();
        for definition in ast.iter_functions() {
            let function = Function::new(definition.name, definition.params.len());
            signatures.insert(function.clone());
            if definition.this_type.is_none() {
                named.insert(function);
            } else {
                methods.insert(function);
            }
        }
        if signatures.len() > max {
            return Err(Diagnostic::at(
                DiagnosticStage::Static,
                None,
                Position::NONE,
                "function count exceeds the profile validation bound",
            ));
        }
        let mut functions = BTreeMap::new();
        let mut imports: BTreeSet<_> = body.imports.values().cloned().collect();
        for function in signatures {
            // Rhai 1.27's filtered clone uses Module::merge_filtered, whose
            // empty destination copies every function. Retain explicitly in a
            // function-only clone so this walk cannot include another body.
            let mut filtered = ast.clone_functions_only();
            filtered.retain_functions(|_, _, name, arity| {
                name == function.name && arity == function.arity
            });
            let function_body = walk(&filtered, &mut count, max)?;
            imports.extend(function_body.imports.values().cloned());
            functions.insert(function, function_body);
        }
        Ok(Self {
            body,
            functions,
            named,
            methods,
            imports,
        })
    }
    #[cfg(feature = "receipts")]
    pub(crate) fn import_paths(&self) -> &BTreeSet<String> {
        &self.imports
    }
    fn check_imports(&self, modules: &ModuleInterfaces) -> Result<(), Diagnostic> {
        if let Some(path) = self
            .imports
            .iter()
            .find(|path| !modules.signatures.contains_key(*path))
        {
            return Err(Diagnostic::at(
                DiagnosticStage::Import,
                None,
                Position::NONE,
                format!("unavailable pinned module {path}"),
            ));
        }
        Ok(())
    }
    fn check_entries(&self, profile: &Profile) -> Result<(), Diagnostic> {
        let declared = profile
            .phases
            .values()
            .flat_map(|phase| &phase.entries)
            .filter_map(|entry| match entry {
                EntryPoint::Function { function, .. } => Some(function.clone()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        for (name, phase) in &profile.phases {
            for entry in &phase.entries {
                if let EntryPoint::Function { function, optional } = entry {
                    let exact = self.named.contains(function);
                    if (!optional && !exact)
                        || self
                            .named
                            .iter()
                            .any(|other| other.name == function.name && !declared.contains(other))
                        || self.methods.iter().any(|other| other.name == function.name)
                    {
                        return Err(Diagnostic::at(
                            DiagnosticStage::EntryPoint,
                            Some(name),
                            Position::NONE,
                            format!(
                                "expected {} with {} parameters",
                                function.name, function.arity
                            ),
                        ));
                    }
                }
            }
        }
        for alternatives in &profile.mutually_exclusive {
            if alternatives.intersection(&self.named).count() > 1 {
                return Err(Diagnostic::at(
                    DiagnosticStage::EntryPoint,
                    None,
                    Position::NONE,
                    "mutually exclusive entry points are both defined",
                ));
            }
        }
        Ok(())
    }
    fn check_known(
        &self,
        interfaces: &BTreeMap<String, Interface>,
        modules: &ModuleInterfaces,
    ) -> Result<(), Diagnostic> {
        let calls = interfaces
            .values()
            .flat_map(|interface| interface.calls.iter().cloned())
            .collect();
        let context = CheckContext {
            name: None,
            dispatch: DynamicDispatch::NativeConfined,
            calls: &calls,
            modules,
            effects: &[],
        };
        self.check_all(&context)
    }
    fn check_phase(
        &self,
        name: &str,
        phase: &Phase,
        interface: &Interface,
        modules: &ModuleInterfaces,
        effects: &[Effect],
    ) -> Result<(), Diagnostic> {
        let context = CheckContext {
            name: Some(name),
            dispatch: phase.dispatch,
            calls: &interface.calls,
            modules,
            effects,
        };
        let mut pending = Vec::new();
        for entry in &phase.entries {
            match entry {
                EntryPoint::ScriptBody => self.check_body(&context, &self.body, &mut pending)?,
                EntryPoint::Function { function, .. } if self.named.contains(function) => {
                    pending.push(function.clone())
                }
                _ => (),
            }
        }
        let mut visited = BTreeSet::new();
        while let Some(function) = pending.pop() {
            if visited.insert(function.clone()) {
                self.check_body(&context, &self.functions[&function], &mut pending)?;
            }
        }
        Ok(())
    }
    #[cfg(feature = "receipts")]
    pub(crate) fn check_module(
        &self,
        phase: &Phase,
        interface: &Interface,
        modules: &ModuleInterfaces,
    ) -> Result<(), Diagnostic> {
        self.check_imports(modules)?;
        self.check_all(&CheckContext {
            name: Some("module"),
            dispatch: phase.dispatch,
            calls: &interface.calls,
            modules,
            effects: &[],
        })
    }
    fn check_all(&self, context: &CheckContext<'_>) -> Result<(), Diagnostic> {
        let mut pending = Vec::new();
        self.check_body(context, &self.body, &mut pending)?;
        for body in self.functions.values() {
            self.check_body(context, body, &mut pending)?;
        }
        Ok(())
    }
    fn check_body(
        &self,
        context: &CheckContext<'_>,
        body: &Body,
        pending: &mut Vec<Function>,
    ) -> Result<(), Diagnostic> {
        for site in &body.sites {
            let denied = |message: String| {
                Diagnostic::at(
                    DiagnosticStage::Static,
                    context.name,
                    site.position,
                    message,
                )
            };
            match &site.kind {
                SiteKind::Eval => {
                    return Err(denied("dynamic code evaluation is disabled".to_owned()));
                }
                SiteKind::Dynamic if context.dispatch == DynamicDispatch::Static => {
                    return Err(denied(
                        "computed call targets are unavailable in this phase".to_owned(),
                    ));
                }
                SiteKind::Dynamic => (),
                SiteKind::Call {
                    call,
                    method,
                    implicit,
                } => {
                    if context.effects.iter().any(|effect| {
                        effect.callable == *call
                            && context
                                .name
                                .is_some_and(|name| !effect.phases.contains(name))
                    }) {
                        return Err(denied(format!(
                            "effect {} is unavailable in this phase",
                            call.function.name
                        )));
                    }
                    let mut local = false;
                    if call.namespace.is_empty() {
                        if self.functions.contains_key(&call.function) {
                            pending.push(call.function.clone());
                            local = true;
                        }
                        if *method && call.function.arity > 0 {
                            let function =
                                Function::new(&call.function.name, call.function.arity - 1);
                            if self.functions.contains_key(&function) {
                                pending.push(function);
                                local = true;
                            }
                        }
                    }
                    let imported = if call.namespace.is_empty() {
                        false
                    } else {
                        let path = body
                            .imports
                            .get(&call.namespace)
                            .or_else(|| self.body.imports.get(&call.namespace));
                        path.and_then(|path| context.modules.signatures.get(path))
                            .is_some_and(|signatures| signatures.contains(&call.function))
                    };
                    if !local
                        && !imported
                        && !context.calls.contains(call)
                        && !builtin(call)
                        && !implicit
                    {
                        return Err(denied(format!(
                            "unknown or unavailable function {} with {} arguments",
                            call.function.name, call.function.arity
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

fn builtin(call: &Callable) -> bool {
    call.namespace.is_empty()
        && matches!(
            (call.function.name.as_str(), call.function.arity),
            (
                "type_of" | "print" | "debug" | "is_shared" | "is_def_var",
                1
            ) | ("is_def_fn", 2 | 3)
        )
}

/// Read literal import paths without loading modules. This lets the native
/// source owner obtain the explicit, authorized closure before validation.
pub fn literal_imports(
    compiler: &mut Engine,
    phase: &Phase,
    source: &str,
) -> Result<BTreeSet<String>, Diagnostic> {
    if !phase
        .limits
        .matches(compiler)
        .map_err(Diagnostic::profile)?
    {
        return Err(Diagnostic::profile(ProfileError::BoundsMismatch));
    }
    let bytes = usize::try_from(phase.limits.source_bytes.get())
        .map_err(|_| Diagnostic::profile(ProfileError::Limit))?;
    let nodes = usize::try_from(phase.limits.ast_nodes.get())
        .map_err(|_| Diagnostic::profile(ProfileError::Limit))?;
    let ast = compile_source(compiler, bytes, source)?;
    Ok(Program::inspect(&ast, nodes)?.imports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspection_walks_each_overload_and_top_level_separately() {
        let mut engine = Engine::new();
        engine.set_optimization_level(OptimizationLevel::None);
        let ast = engine.compile("root_call(); fn first() { alpha() } fn first(x) { beta(x) } fn second() { gamma() }").unwrap();
        let program = Program::inspect(&ast, 64).unwrap();
        let called = |body: &Body| {
            body.sites
                .iter()
                .filter_map(|site| match &site.kind {
                    SiteKind::Call { call, .. } => Some(call.function.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(called(&program.body), [Function::new("root_call", 0)]);
        assert_eq!(
            called(&program.functions[&Function::new("first", 0)]),
            [Function::new("alpha", 0)]
        );
        assert_eq!(
            called(&program.functions[&Function::new("first", 1)]),
            [Function::new("beta", 1)]
        );
        assert_eq!(
            called(&program.functions[&Function::new("second", 0)]),
            [Function::new("gamma", 0)]
        );
    }
}
