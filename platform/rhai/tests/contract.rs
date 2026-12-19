use std::{
    collections::{BTreeMap, BTreeSet},
    num::{NonZeroU32, NonZeroU64},
};
use veoveo_rhai::*;

fn profile() -> Profile {
    let n = NonZeroU32::new(16).unwrap();
    let limits = Limits {
        source_bytes: n,
        operations: NonZeroU64::new(16).unwrap(),
        call_levels: n,
        expression_depth: n,
        function_expression_depth: n,
        array_items: n,
        map_entries: n,
        string_bytes: n,
        variables: n,
        functions: n,
        ast_nodes: n,
    };
    Profile {
        name: "example.profile".to_owned(),
        imports: ImportMode::Disabled,
        phases: BTreeMap::from([(
            "body".to_owned(),
            Phase {
                limits,
                dispatch: DynamicDispatch::Static,
                strict_map_properties: true,
                entries: vec![EntryPoint::ScriptBody],
            },
        )]),
        mutually_exclusive: vec![],
        effects: vec![],
    }
}

#[test]
fn profile_structure_can_be_checked_without_an_engine() {
    let mut profile = profile();
    assert!(profile.validate().is_ok());
    profile.effects.push(Effect {
        callable: Callable::global("effect", 0),
        phases: BTreeSet::from(["not_declared".to_owned()]),
    });
    assert_eq!(profile.validate(), Err(ProfileError::Invalid));
}

#[cfg(feature = "schema")]
#[test]
fn typed_profile_and_module_limits_publish_schemas_without_an_engine() {
    assert!(schemars::schema_for!(Profile).as_object().is_some());
    assert!(schemars::schema_for!(ModuleLimits).as_object().is_some());
    assert!(schemars::schema_for!(Diagnostic).as_object().is_some());
    #[cfg(feature = "pins")]
    assert!(schemars::schema_for!(ModulePin).as_object().is_some());
}
