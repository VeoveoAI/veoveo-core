use sha2::{Digest as _, Sha384};
use std::{collections::BTreeSet, convert::Infallible, num::NonZeroUsize};
use veoveo_ontology::*;
use veoveo_types::Sha384Digest;

fn scope(name: &str) -> ScopeId {
    ScopeId::new(format!("urn:example:scope:{name}")).unwrap()
}
fn source(name: &str, bytes: &'static [u8]) -> SourceBytes<'static> {
    let revision = SourceRevision {
        source: SourceId::new(format!("urn:example:source:{name}")).unwrap(),
        revision: RevisionId::new("exact-revision").unwrap(),
    };
    SourceBytes {
        pin: ScopePin {
            scope: scope(name),
            source: SourcePin {
                revision: revision.clone(),
                digest: Sha384Digest::from_bytes(Sha384::digest(bytes).into()),
            },
        },
        bytes,
        contributors: BTreeSet::from([revision]),
    }
}
fn local(name: &str) -> LocalName {
    LocalName::new(name).unwrap()
}
fn type_id(name: &str) -> TypeId {
    TypeId::new(format!("urn:example:type:{name}")).unwrap()
}
fn entity_id(name: &str) -> EntityId {
    EntityId::new(format!("urn:example:entity:{name}")).unwrap()
}
fn instance_id(name: &str) -> InstanceId {
    InstanceId::new(format!("urn:example:instance:{name}")).unwrap()
}
fn relation_id(name: &str) -> RelationshipId {
    RelationshipId::new(format!("urn:example:relation:{name}")).unwrap()
}
fn fact_id(name: &str) -> FactId {
    FactId::new(format!("urn:example:fact:{name}")).unwrap()
}
fn capability(name: &str) -> CapabilityId {
    CapabilityId::new(format!("urn:example:capability:{name}")).unwrap()
}
fn limits() -> CompositionLimits {
    CompositionLimits {
        sources: NonZeroUsize::new(16).unwrap(),
        bytes: NonZeroUsize::new(4096).unwrap(),
        depth: NonZeroUsize::new(8).unwrap(),
        declarations: NonZeroUsize::new(128).unwrap(),
    }
}
fn term(id: &str, alias: &str, parents: Vec<Reference<TypeId>>) -> TypeDeclaration {
    TypeDeclaration {
        id: type_id(id),
        alias: local(alias),
        parents,
    }
}

#[test]
fn diamond_closure_has_one_source_and_direct_alias_visibility() {
    let root = source("root", b"root");
    let left = source("left", b"left");
    let right = source("right", b"right");
    let shared = source("shared", b"shared");
    let unreachable = source("unreachable", b"unreachable");
    let mut seen = Vec::new();
    let decode = |pin: &ScopePin, bytes: &[u8]| -> Result<ScopeDeclaration, Infallible> {
        seen.push(pin.scope.clone());
        let mut declaration = ScopeDeclaration::new(pin.scope.clone());
        match bytes {
            b"root" => {
                declaration.imports = vec![right.pin.clone(), left.pin.clone()];
            }
            b"left" => {
                declaration.imports.push(shared.pin.clone());
                declaration.types.push(term(
                    "left",
                    "Item",
                    vec![Reference::Id(type_id("shared"))],
                ));
            }
            b"right" => {
                declaration.imports.push(shared.pin.clone());
                declaration.types.push(term(
                    "right",
                    "Item",
                    vec![Reference::Name(local("Common"))],
                ));
            }
            b"shared" => declaration.types.push(term("shared", "Common", vec![])),
            _ => panic!("unreachable source was decoded"),
        }
        Ok(declaration)
    };
    let composition = compose(
        &root.pin,
        &[
            unreachable,
            right.clone(),
            shared.clone(),
            root.clone(),
            left.clone(),
        ],
        &BTreeSet::new(),
        limits(),
        decode,
    )
    .unwrap();
    assert_eq!(
        seen,
        vec![
            scope("root"),
            scope("left"),
            scope("shared"),
            scope("right")
        ]
    );
    assert_eq!(
        composition
            .closure()
            .iter()
            .map(|source| source.pin.scope.clone())
            .collect::<Vec<_>>(),
        vec![
            scope("shared"),
            scope("left"),
            scope("right"),
            scope("root")
        ]
    );
    assert_eq!(composition.closure()[0].contributors, shared.contributors);
    assert!(composition.is_subtype(&type_id("left"), &type_id("shared")));
    assert!(composition.is_subtype(&type_id("right"), &type_id("right")));
    assert!(!composition.is_subtype(&type_id("missing"), &type_id("missing")));
    assert!(matches!(
        composition.resolve_type(&root.pin.scope, &Reference::Name(local("Item"))),
        Err(CompositionError::Ambiguous { .. })
    ));
    assert_eq!(
        composition
            .resolve_type(
                &root.pin.scope,
                &Reference::Qualified {
                    scope: left.pin.scope.clone(),
                    name: local("Item")
                }
            )
            .unwrap(),
        type_id("left")
    );
    for reference in [
        Reference::Name(local("Common")),
        Reference::Id(type_id("shared")),
        Reference::Qualified {
            scope: shared.pin.scope.clone(),
            name: local("Common"),
        },
    ] {
        assert!(matches!(
            composition.resolve_type(&root.pin.scope, &reference),
            Err(CompositionError::ReferenceUnavailable(_))
        ));
    }
    assert_eq!(
        composition
            .resolve_type(&right.pin.scope, &Reference::Name(local("Common")))
            .unwrap(),
        type_id("shared")
    );
}

#[test]
fn checks_bytes_before_decode_and_retains_reader_contributors() {
    let mut original = source("root", b"first");
    original.contributors = BTreeSet::from([SourceRevision {
        source: SourceId::new("urn:example:contributor").unwrap(),
        revision: RevisionId::new("contributor-revision").unwrap(),
    }]);
    let mut wrong = original.clone();
    wrong.bytes = b"second";
    let mut calls = 0;
    let no_decode = |_: &ScopePin, _: &[u8]| -> Result<ScopeDeclaration, Infallible> {
        calls += 1;
        panic!("wrong bytes reached decoder")
    };
    assert!(matches!(
        compose(
            &original.pin,
            &[wrong],
            &BTreeSet::new(),
            limits(),
            no_decode
        ),
        Err(CompositionError::DigestMismatch(_))
    ));
    assert_eq!(calls, 0);
    let decode = |pin: &ScopePin, bytes: &[u8]| -> Result<ScopeDeclaration, Infallible> {
        let mut result = ScopeDeclaration::new(pin.scope.clone());
        let name = std::str::from_utf8(bytes).unwrap();
        result.types.push(term(name, name, vec![]));
        Ok(result)
    };
    let first = compose(
        &original.pin,
        std::slice::from_ref(&original),
        &BTreeSet::new(),
        limits(),
        decode,
    )
    .unwrap();
    assert_eq!(first.closure()[0].contributors, original.contributors);
    let mut revised = source("root", b"second");
    revised.pin.source.revision.revision = RevisionId::new("new-revision").unwrap();
    assert!(matches!(
        compose(
            &original.pin,
            std::slice::from_ref(&revised),
            &BTreeSet::new(),
            limits(),
            decode
        ),
        Err(CompositionError::PinMismatch(_))
    ));
    let second = compose(
        &revised.pin,
        std::slice::from_ref(&revised),
        &BTreeSet::new(),
        limits(),
        decode,
    )
    .unwrap();
    assert!(first.types().contains_key(&type_id("first")));
    assert!(second.types().contains_key(&type_id("second")));
    assert!(!second.types().contains_key(&type_id("first")));
    let mut missing = original.clone();
    missing.contributors.clear();
    assert!(matches!(
        compose(
            &original.pin,
            &[missing],
            &BTreeSet::new(),
            limits(),
            decode
        ),
        Err(CompositionError::MissingContributor(_))
    ));
}

#[test]
fn relationship_roles_validate_types_counts_and_distinct_instances() {
    let root = source("root", b"valid");
    let make = |pin: &ScopePin, bytes: &[u8]| -> Result<ScopeDeclaration, Infallible> {
        let mut d = ScopeDeclaration::new(pin.scope.clone());
        d.types = vec![
            term("base", "Base", vec![]),
            term("special", "Special", vec![Reference::Name(local("Base"))]),
            term("other", "Other", vec![]),
        ];
        d.entities = vec![EntityDeclaration {
            id: entity_id("e"),
            alias: local("Entity"),
            types: vec![Reference::Id(type_id(if bytes == b"wrong-type" {
                "other"
            } else {
                "special"
            }))],
        }];
        d.instances = vec![
            InstanceDeclaration {
                id: instance_id("one"),
                alias: local("One"),
                entity: Reference::Name(local("Entity")),
            },
            InstanceDeclaration {
                id: instance_id("two"),
                alias: local("Two"),
                entity: Reference::Id(entity_id("e")),
            },
        ];
        d.relationships = vec![RelationshipDeclaration {
            id: relation_id("rel"),
            alias: local("Rel"),
            roles: vec![
                RoleDeclaration {
                    name: local("primary"),
                    kind: RoleKind::Entity,
                    target: Reference::Id(type_id("base")),
                    min: 1,
                    max: Some(1),
                },
                RoleDeclaration {
                    name: local("members"),
                    kind: RoleKind::Instance,
                    target: Reference::Id(type_id("base")),
                    min: 2,
                    max: Some(2),
                },
                RoleDeclaration {
                    name: local("optional"),
                    kind: RoleKind::Either,
                    target: Reference::Id(type_id("base")),
                    min: 0,
                    max: Some(1),
                },
            ],
            keys: vec![],
        }];
        let mut members = vec![
            ParticipantReference::Instance(Reference::Name(local("One"))),
            ParticipantReference::Instance(Reference::Name(local(if bytes == b"duplicate" {
                "One"
            } else {
                "Two"
            }))),
        ];
        if bytes == b"incomplete" {
            members.pop();
        }
        d.facts = vec![FactDeclaration {
            id: fact_id("f"),
            relationship: Reference::Name(local("Rel")),
            assignments: vec![
                RoleAssignment {
                    role: local("primary"),
                    participants: vec![ParticipantReference::Entity(Reference::Name(local(
                        "Entity",
                    )))],
                },
                RoleAssignment {
                    role: local("members"),
                    participants: members,
                },
            ],
        }];
        Ok(d)
    };
    let composed = compose(
        &root.pin,
        std::slice::from_ref(&root),
        &BTreeSet::new(),
        limits(),
        make,
    )
    .unwrap();
    assert_eq!(composed.instances().len(), 2);
    assert_eq!(
        composed.facts()[&fact_id("f")].assignments[&local("members")].len(),
        2
    );
    assert!(composed.facts()[&fact_id("f")].assignments[&local("optional")].is_empty());
    assert_eq!(
        composed.relationships()[&relation_id("rel")]
            .definition
            .roles
            .len(),
        3
    );
    for invalid in [b"wrong-type".as_slice(), b"duplicate", b"incomplete"] {
        let source = source("root", invalid);
        assert!(matches!(
            compose(
                &source.pin,
                std::slice::from_ref(&source),
                &BTreeSet::new(),
                limits(),
                make
            ),
            Err(CompositionError::InvalidFact(_))
        ));
    }
}

#[test]
fn missing_duplicate_cyclic_and_bounded_inputs_fail_before_projection() {
    let root = source("root", b"root");
    let child = source("child", b"child");
    let declare = |pin: &ScopePin, bytes: &[u8]| -> Result<ScopeDeclaration, Infallible> {
        let mut d = ScopeDeclaration::new(pin.scope.clone());
        if bytes == b"root" {
            d.imports.push(child.pin.clone());
        } else {
            d.imports.push(root.pin.clone());
        }
        Ok(d)
    };
    assert!(matches!(
        compose(
            &root.pin,
            std::slice::from_ref(&root),
            &BTreeSet::new(),
            limits(),
            declare
        ),
        Err(CompositionError::MissingSource(_))
    ));
    assert!(matches!(
        compose(
            &root.pin,
            &[root.clone(), child.clone()],
            &BTreeSet::new(),
            limits(),
            declare
        ),
        Err(CompositionError::ImportCycle(_))
    ));
    assert!(matches!(
        compose(
            &root.pin,
            &[root.clone(), root.clone()],
            &BTreeSet::new(),
            limits(),
            declare
        ),
        Err(CompositionError::DuplicateSource(_))
    ));
    let mut bounded = limits();
    bounded.depth = NonZeroUsize::new(1).unwrap();
    assert!(matches!(
        compose(
            &root.pin,
            &[root.clone(), child.clone()],
            &BTreeSet::new(),
            bounded,
            declare
        ),
        Err(CompositionError::Limit("import depth"))
    ));
    bounded = limits();
    bounded.bytes = NonZeroUsize::new(1).unwrap();
    assert!(matches!(
        compose(
            &root.pin,
            std::slice::from_ref(&root),
            &BTreeSet::new(),
            bounded,
            declare
        ),
        Err(CompositionError::Limit("source bytes"))
    ));
    for failure in ["alias", "cycle", "capability", "identity", "weight"] {
        let error = compose(
            &root.pin,
            std::slice::from_ref(&root),
            &BTreeSet::new(),
            limits(),
            |pin, _| -> Result<ScopeDeclaration, Infallible> {
                let mut d = ScopeDeclaration::new(pin.scope.clone());
                match failure {
                    "alias" => d.types = vec![term("a", "A", vec![]), term("b", "A", vec![])],
                    "cycle" => {
                        d.types = vec![
                            term("a", "A", vec![Reference::Id(type_id("b"))]),
                            term("b", "B", vec![Reference::Id(type_id("a"))]),
                        ]
                    }
                    "capability" => d.requirements.push(capability("required")),
                    "identity" => d.types = vec![term("a", "A", vec![]), term("a", "B", vec![])],
                    _ => d.types = vec![term("a", "A", vec![Reference::Id(type_id("a")); 129])],
                }
                Ok(d)
            },
        )
        .unwrap_err();
        assert!(match failure {
            "alias" => matches!(error, CompositionError::DuplicateAlias { .. }),
            "cycle" => matches!(error, CompositionError::SubtypeCycle),
            "capability" => matches!(error, CompositionError::MissingCapability { .. }),
            "identity" => matches!(error, CompositionError::DuplicateIdentity(_)),
            _ => matches!(error, CompositionError::Limit("declaration count")),
        });
    }
}

#[test]
fn declared_keys_enforce_uniqueness_across_independent_facts() {
    let make = |pin: &ScopePin, bytes: &[u8]| -> Result<ScopeDeclaration, Infallible> {
        let mut d = ScopeDeclaration::new(pin.scope.clone());
        d.types.push(term("t", "T", vec![]));
        for name in ["A", "B", "C", "D"] {
            d.entities.push(EntityDeclaration {
                id: entity_id(name),
                alias: local(name),
                types: vec![Reference::Id(type_id("t"))],
            });
        }
        let role = |name: &str, min, max| RoleDeclaration {
            name: local(name),
            kind: RoleKind::Entity,
            target: Reference::Id(type_id("t")),
            min,
            max,
        };
        d.relationships.push(RelationshipDeclaration {
            id: relation_id("r"),
            alias: local("R"),
            roles: vec![
                role("from", 1, Some(1)),
                role("to", 1, Some(1)),
                role("other", 0, None),
            ],
            keys: if bytes == b"tuple" {
                vec![BTreeSet::from([local("from"), local("to")])]
            } else if bytes == b"both" {
                vec![
                    BTreeSet::from([local("from")]),
                    BTreeSet::from([local("to")]),
                ]
            } else if bytes == b"invalid" {
                vec![BTreeSet::from([local("other")])]
            } else {
                vec![BTreeSet::from([local("from")])]
            },
        });
        let fact = |id: &str, a: &str, b: &str| FactDeclaration {
            id: fact_id(id),
            relationship: Reference::Id(relation_id("r")),
            assignments: vec![
                RoleAssignment {
                    role: local("from"),
                    participants: vec![ParticipantReference::Entity(Reference::Name(local(a)))],
                },
                RoleAssignment {
                    role: local("to"),
                    participants: vec![ParticipantReference::Entity(Reference::Name(local(b)))],
                },
            ],
        };
        d.facts.push(fact("one", "A", "B"));
        d.facts
            .push(if bytes == b"conflicting" || bytes == b"tuple" {
                fact("two", "A", "D")
            } else {
                fact("two", "C", "B")
            });
        Ok(d)
    };
    for bytes in [
        b"valid".as_slice(),
        b"tuple",
        b"both",
        b"conflicting",
        b"invalid",
    ] {
        let source = source("root", bytes);
        let result = compose(
            &source.pin,
            std::slice::from_ref(&source),
            &BTreeSet::new(),
            limits(),
            make,
        );
        match bytes {
            b"both" | b"conflicting" => assert!(matches!(
                result,
                Err(CompositionError::DuplicateRelationshipKey { .. })
            )),
            b"invalid" => assert!(matches!(result, Err(CompositionError::InvalidRoles(_)))),
            _ => assert_eq!(result.unwrap().facts().len(), 2),
        }
    }
}
