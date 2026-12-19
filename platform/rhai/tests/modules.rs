#![cfg(feature = "receipts")]
use sha2::{Digest as _, Sha384};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::{NonZeroU32, NonZeroU64},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use veoveo_rhai::*;
use veoveo_types::Sha384Digest;

fn nz(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap()
}
fn phase() -> Phase {
    Phase {
        limits: Limits {
            source_bytes: nz(4096),
            operations: NonZeroU64::new(5000).unwrap(),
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
        entries: vec![EntryPoint::ScriptBody],
    }
}
fn limits() -> ModuleLimits {
    ModuleLimits {
        count: nz(8),
        bytes: nz(8192),
        depth: nz(4),
    }
}
fn source<'a>(path: &str, content: &'a str) -> ModuleSource<'a> {
    ModuleSource {
        pin: ModulePin {
            import_path: path.to_owned(),
            identity: format!("urn:example:module:{path}"),
            revision: "pinned-revision".to_owned(),
            digest: Sha384Digest::from_bytes(Sha384::digest(content.as_bytes()).into()),
        },
        bytes: content.as_bytes(),
    }
}

#[test]
fn pinned_modules_validate_without_initialization_and_admit_dependency_first() {
    let phase = phase();
    let profile = Profile {
        name: "example.imports".to_owned(),
        imports: ImportMode::Pinned,
        phases: BTreeMap::from([("body".to_owned(), phase.clone())]),
        mutually_exclusive: vec![],
        effects: vec![],
    };
    let a = source("a", "import \"b\" as b; fn answer() { b::value() + 1 }");
    let b = source("b", "let observed=observe(); fn value() { 41 }");
    let root = "import \"a\" as a; a::answer()";
    let mut compiler = phase.engine(ImportMode::Pinned).unwrap();
    let roots = literal_imports(&mut compiler, &phase, root).unwrap();
    assert_eq!(roots, BTreeSet::from(["a".to_owned()]));
    let calls = Arc::new(AtomicUsize::new(0));
    let mut pure = phase.engine(ImportMode::Pinned).unwrap();
    let counter = calls.clone();
    // This synthetic counter observes module evaluation; it performs no domain effect.
    pure.register_fn("observe", move || {
        counter.fetch_add(1, Ordering::SeqCst);
        0_i64
    });
    let prepared = prepare_modules(&phase, pure, &roots, &[a, b], limits()).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        prepared
            .pins()
            .iter()
            .map(|pin| pin.import_path.as_str())
            .collect::<Vec<_>>(),
        ["b", "a"]
    );
    let interfaces = BTreeMap::from([(
        "body".to_owned(),
        Interface::capture(&phase, &compiler).unwrap(),
    )]);
    let checked = validate(
        &profile,
        &mut compiler,
        &interfaces,
        prepared.interfaces(),
        root,
    )
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let receipt = checked.receipt(QUALIFIED_ENGINE_REVISION).unwrap();
    assert_eq!(receipt.modules, prepared.pins());
    assert_eq!(
        receipt.source_digest,
        Sha384Digest::from_bytes(Sha384::digest(root.as_bytes()).into())
    );
    let repeated = validate(
        &profile,
        &mut compiler,
        &interfaces,
        prepared.interfaces(),
        root,
    )
    .unwrap()
    .receipt(QUALIFIED_ENGINE_REVISION)
    .unwrap();
    assert_eq!(receipt, repeated);
    let admitted = prepared.admit(&checked).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    admitted.install(&mut compiler).unwrap();
    assert_eq!(compiler.eval_ast::<i64>(checked.ast()).unwrap(), 42);
}

#[test]
fn malformed_closures_fail_before_evaluation() {
    let phase = phase();
    let roots = BTreeSet::from(["a".to_owned()]);
    let prepare = |sources: &[ModuleSource<'_>], limits| {
        prepare_modules(
            &phase,
            phase.engine(ImportMode::Pinned).unwrap(),
            &roots,
            sources,
            limits,
        )
    };
    assert!(matches!(
        prepare(&[source("a", "import \"b\" as b; 1")], limits()),
        Err(ModuleError::Missing(_))
    ));
    assert!(matches!(
        prepare(
            &[
                source("a", "import \"b\" as b; 1"),
                source("b", "import \"a\" as a; 1")
            ],
            limits()
        ),
        Err(ModuleError::Cycle(_))
    ));
    let mut wrong = source("a", "1");
    wrong.bytes = b"2";
    assert!(matches!(
        prepare(&[wrong], limits()),
        Err(ModuleError::DigestMismatch(_))
    ));
    assert!(matches!(
        prepare(&[source("a", "1"), source("a", "2")], limits()),
        Err(ModuleError::Invalid)
    ));
    assert!(matches!(
        prepare(&[source("a", "1"), source("b", "2")], limits()),
        Err(ModuleError::Invalid)
    ));
    assert!(matches!(
        prepare(
            &[source("a", "let path=\"b\"; import path as b; 1")],
            limits()
        ),
        Err(ModuleError::Validation { .. })
    ));
    assert!(matches!(
        prepare(
            &[source("a", "import \"b\" as b; 1"), source("b", "1")],
            ModuleLimits {
                depth: nz(1),
                ..limits()
            }
        ),
        Err(ModuleError::Limit("depth"))
    ));
}
