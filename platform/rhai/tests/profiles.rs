use std::{
    collections::{BTreeMap, BTreeSet},
    num::{NonZeroU32, NonZeroU64},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use veoveo_rhai::*;

fn nz(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap()
}
fn phase(entries: Vec<EntryPoint>) -> Phase {
    Phase {
        limits: Limits {
            source_bytes: nz(4096),
            operations: NonZeroU64::new(1000).unwrap(),
            call_levels: nz(32),
            expression_depth: nz(32),
            function_expression_depth: nz(16),
            array_items: nz(128),
            map_entries: nz(64),
            string_bytes: nz(4096),
            variables: nz(128),
            functions: nz(32),
            ast_nodes: nz(1000),
        },
        dispatch: DynamicDispatch::Static,
        strict_map_properties: true,
        entries,
    }
}
fn entry(name: &str, arity: usize, optional: bool) -> EntryPoint {
    EntryPoint::Function {
        function: Function::new(name, arity),
        optional,
    }
}

#[test]
fn bounds_metadata_and_static_validation_are_from_actual_phase_engines() {
    let setup = phase(vec![entry("initialize", 0, false)]);
    let step = phase(vec![entry("step", 1, true), entry("alternate", 1, true)]);
    let profile = Profile {
        name: "example.script".to_owned(),
        imports: ImportMode::Disabled,
        phases: BTreeMap::from([
            ("setup".to_owned(), setup.clone()),
            ("step".to_owned(), step.clone()),
        ]),
        mutually_exclusive: vec![BTreeSet::from([
            Function::new("step", 1),
            Function::new("alternate", 1),
        ])],
        effects: vec![Effect {
            callable: Callable::global("host_effect", 0),
            phases: BTreeSet::from(["setup".to_owned()]),
        }],
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let mut compiler = setup.engine(profile.imports).unwrap();
    let counter = calls.clone();
    compiler.register_fn("host_effect", move || {
        counter.fetch_add(1, Ordering::SeqCst);
        7_i64
    });
    let step_engine = step.engine(profile.imports).unwrap();
    let interfaces = BTreeMap::from([
        (
            "setup".to_owned(),
            Interface::capture(&setup, &compiler).unwrap(),
        ),
        (
            "step".to_owned(),
            Interface::capture(&step, &step_engine).unwrap(),
        ),
    ]);
    assert!(
        interfaces["setup"]
            .calls()
            .contains(&Callable::global("host_effect", 0))
    );
    assert!(
        !interfaces["step"]
            .calls()
            .contains(&Callable::global("host_effect", 0))
    );
    assert!(
        interfaces["setup"]
            .metadata()
            .to_string()
            .contains("host_effect")
    );
    assert_eq!(compiler.max_operations(), setup.limits.operations.get());
    assert_eq!(compiler.max_array_size(), 128);
    let valid = "fn initialize() { host_effect() } fn step(t) { helper(t) } fn helper(t) { if t > 0 { helper(t - 1) } else { 0 } }";
    let checked = validate(
        &profile,
        &mut compiler,
        &interfaces,
        &ModuleInterfaces::empty(),
        valid,
    )
    .unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "validation never ran host_effect"
    );
    assert_eq!(
        compiler
            .call_fn::<i64>(&mut rhai::Scope::new(), checked.ast(), "initialize", ())
            .unwrap(),
        7
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    for (source, stage, phase) in [
        (
            "fn initialize() { 0 } fn step(t) { helper(t) } fn helper(t) { host_effect() }",
            DiagnosticStage::Static,
            Some("step"),
        ),
        (
            "fn initialize() { absent() }",
            DiagnosticStage::Static,
            None,
        ),
        (
            "fn initialize() { 0 } fn step(a,b) { 0 }",
            DiagnosticStage::EntryPoint,
            Some("step"),
        ),
        (
            "fn initialize() { 0 } fn step(t) { 0 } fn alternate(t) { 0 }",
            DiagnosticStage::EntryPoint,
            None,
        ),
        (
            "fn initialize() { let f=Fn(\"host_effect\"); call(f) }",
            DiagnosticStage::Static,
            Some("setup"),
        ),
    ] {
        let error = validate(
            &profile,
            &mut compiler,
            &interfaces,
            &ModuleInterfaces::empty(),
            source,
        )
        .err()
        .expect(source);
        assert_eq!(error.stage, stage, "{error}");
        assert_eq!(error.phase.as_deref(), phase, "{error}");
    }
    assert!(
        validate(
            &profile,
            &mut compiler,
            &interfaces,
            &ModuleInterfaces::empty(),
            "fn initialize() { eval(\"host_effect()\") }"
        )
        .is_err()
    );
    assert!(
        validate(
            &profile,
            &mut compiler,
            &interfaces,
            &ModuleInterfaces::empty(),
            "fn initialize() { import \"absent\" as a; a::foo() }"
        )
        .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    compiler.set_max_operations(100);
    assert!(matches!(
        Interface::capture(&setup, &compiler),
        Err(ProfileError::BoundsMismatch)
    ));
}

#[test]
fn top_level_and_registered_method_receiver_are_distinct_from_named_entry() {
    let phase = phase(vec![EntryPoint::ScriptBody]);
    let profile = Profile {
        name: "example.body".to_owned(),
        imports: ImportMode::Disabled,
        phases: BTreeMap::from([("body".to_owned(), phase.clone())]),
        mutually_exclusive: vec![],
        effects: vec![],
    };
    let mut compiler = phase.engine(profile.imports).unwrap();
    compiler.register_fn("combine", |a: i64, b: i64| a + b);
    let interfaces = BTreeMap::from([(
        "body".to_owned(),
        Interface::capture(&phase, &compiler).unwrap(),
    )]);
    let checked = validate(
        &profile,
        &mut compiler,
        &interfaces,
        &ModuleInterfaces::empty(),
        "let a = 2; a.combine(3)",
    )
    .unwrap();
    assert_eq!(compiler.eval_ast::<i64>(checked.ast()).unwrap(), 5);
    let error = validate(
        &profile,
        &mut compiler,
        &interfaces,
        &ModuleInterfaces::empty(),
        "let a = 2; a.combine()",
    )
    .err()
    .unwrap();
    assert_eq!(error.stage, DiagnosticStage::Static);
    assert!(
        validate(
            &profile,
            &mut compiler,
            &interfaces,
            &ModuleInterfaces::empty(),
            &" ".repeat(4097)
        )
        .is_err()
    );
    let mut lower = phase.clone();
    lower.limits.ast_nodes = nz(1);
    let lowered = Profile {
        phases: BTreeMap::from([("body".to_owned(), lower.clone())]),
        ..profile
    };
    let interfaces = BTreeMap::from([(
        "body".to_owned(),
        Interface::capture(&lower, &compiler).unwrap(),
    )]);
    assert_eq!(
        validate(
            &lowered,
            &mut compiler,
            &interfaces,
            &ModuleInterfaces::empty(),
            "let a=1; a + 1"
        )
        .err()
        .unwrap()
        .stage,
        DiagnosticStage::Static
    );
}

#[test]
fn generated_binding_metadata_agrees_with_engine_capture() {
    #[derive(Clone)]
    struct FixtureType;

    let phase = phase(vec![EntryPoint::ScriptBody]);
    let mut engine = phase.engine(ImportMode::Disabled).unwrap();
    engine.register_type_with_name::<FixtureType>("FixtureType");
    engine.register_fn("fixture_host", || 1_i64);
    engine.register_fn("fixture_host", |value: i64| value);
    engine.register_fn("fixture_host", |value: bool| value);
    let mut nested = rhai::Module::new();
    nested.set_native_fn("read", |value: i64| Ok(value));
    let mut outer = rhai::Module::new();
    outer.set_sub_module("nested", nested);
    engine.register_static_module("outer", outer.into());

    let interface = Interface::capture(&phase, &engine).unwrap();
    let published = binding_calls(interface.metadata()).unwrap();
    assert!(published.is_subset(interface.calls()));
    for call in [
        Callable::global("fixture_host", 0),
        Callable::global("fixture_host", 1),
        Callable {
            namespace: "outer::nested".to_owned(),
            function: Function::new("read", 1),
        },
    ] {
        assert!(published.contains(&call), "{call:?}");
        assert!(interface.calls().contains(&call));
    }
    assert_eq!(
        interface.metadata()["functions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["name"] == "fixture_host")
            .count(),
        3
    );
    assert!(
        interface.metadata()["customTypes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["displayName"] == "FixtureType")
    );
}
