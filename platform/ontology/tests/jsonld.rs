#![cfg(feature = "jsonld")]
use serde_json::{Value, json};
use sha2::{Digest as _, Sha384};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
};
use veoveo_ontology::*;
use veoveo_types::Sha384Digest;

const DOMAIN: &[u8] = include_bytes!("fixtures/definition-domain.jsonld");
const PROJECT: &[u8] = include_bytes!("fixtures/definition-project.jsonld");
const WORLD: &[u8] = include_bytes!("fixtures/definition-world.jsonld");
const IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";
const NOTATION: &str = "http://www.w3.org/2004/02/skos/core#notation";
const SPECIALIZATION: &str = "http://www.w3.org/ns/prov#specializationOf";
const OBSERVED: &str = "urn:example:property:observed";

fn limits() -> CompositionLimits {
    CompositionLimits {
        sources: NonZeroUsize::new(8).unwrap(),
        bytes: NonZeroUsize::new(64 * 1024).unwrap(),
        depth: NonZeroUsize::new(4).unwrap(),
        declarations: NonZeroUsize::new(256).unwrap(),
    }
}
fn scope(name: &str) -> ScopeId {
    ScopeId::new(format!("urn:example:scope:{name}")).unwrap()
}
fn source<'a>(name: &str, bytes: &'a [u8]) -> SourceBytes<'a> {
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
fn admitted(root: &ScopePin, sources: &[SourceBytes<'_>]) -> Result<Composition, CompositionError> {
    let pins = sources
        .iter()
        .map(|source| (source.pin.scope.clone(), source.pin.clone()))
        .collect::<BTreeMap<_, _>>();
    compose(
        root,
        sources,
        &BTreeSet::from([CapabilityId::new("urn:example:capability:measure").unwrap()]),
        limits(),
        |pin, bytes| decode_definition(pin, bytes, &pins, limits()),
    )
}
fn graph(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}
fn changed(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut value = graph(bytes);
    edit(&mut value);
    serde_json::to_vec(&value).unwrap()
}
fn project_world(project: &[u8], world: &[u8]) -> Result<Composition, CompositionError> {
    let root = source("world", world);
    let pin = root.pin.clone();
    admitted(
        &pin,
        &[root, source("project", project), source("domain", DOMAIN)],
    )
}

#[test]
fn composes_imported_classes_relationships_and_distinct_instances() {
    let result = project_world(PROJECT, WORLD).unwrap();
    assert_eq!(
        result
            .closure()
            .iter()
            .map(|item| item.pin.scope.clone())
            .collect::<Vec<_>>(),
        [scope("domain"), scope("project"), scope("world")]
    );
    assert_eq!(result.entities().len(), 3);
    assert_eq!(result.instances().len(), 2);
    assert_eq!(result.facts().len(), 2);
    assert_eq!(
        result
            .relationships()
            .values()
            .next()
            .unwrap()
            .definition
            .keys
            .len(),
        2
    );
    let device = TypeId::new("urn:example:class:Device").unwrap();
    let sensor = TypeId::new("urn:example:class:Sensor").unwrap();
    assert!(result.is_subtype(&sensor, &device));
    let subject = "urn:example:instance:local-sensor";
    let object = "urn:example:instance:local-reading";
    let payload =
        serde_json::to_vec(&[scope("world").as_str(), subject, OBSERVED, object]).unwrap();
    let fact_id =
        FactId::new(Sha384Digest::from_bytes(Sha384::digest(payload).into()).to_string()).unwrap();
    let fact = &result.facts()[&fact_id];
    for (role, id) in [("subject", subject), ("object", object)] {
        assert_eq!(
            fact.assignments[&LocalName::new(role).unwrap()],
            BTreeSet::from([Participant::Instance(InstanceId::new(id).unwrap())])
        );
    }
    assert_eq!(
        result
            .resolve_participant(
                &scope("world"),
                &ParticipantId::new("urn:example:entity:Sensor").unwrap()
            )
            .unwrap(),
        Participant::Entity(EntityId::new("urn:example:entity:Sensor").unwrap())
    );
    let reordered = changed(WORLD, |world| world.as_array_mut().unwrap().reverse());
    let second = project_world(PROJECT, &reordered).unwrap();
    assert_eq!(result.facts(), second.facts());
    assert_ne!(
        result.closure()[2].pin.source.digest,
        second.closure()[2].pin.source.digest
    );
    // Distinct aliases in separate scopes can describe separate identities.
    assert_eq!(
        result.instances()[&InstanceId::new(object).unwrap()]
            .alias
            .as_str(),
        "Second"
    );
}

#[test]
fn rejects_conflicting_keys_missing_direct_imports_and_unsupported_assertions() {
    let conflicting =
        changed(
            PROJECT,
            |project| {
                project[2][OBSERVED] =
                    json!([{"@id":"urn:example:entity:First"},{"@id":"urn:example:entity:Second"}])
            },
        );
    assert!(matches!(
        project_world(&conflicting, WORLD),
        Err(CompositionError::DuplicateRelationshipKey { .. })
    ));
    let conflicting = changed(WORLD, |world| {
        world[1][OBSERVED] = json!([{"@id":"urn:example:entity:First"}])
    });
    assert!(matches!(
        project_world(PROJECT, &conflicting),
        Err(CompositionError::DuplicateRelationshipKey { .. })
    ));
    let transitive = changed(WORLD, |world| {
        world[0][IMPORTS] = json!([{"@id":"urn:example:scope:project"}])
    });
    assert!(matches!(
        project_world(PROJECT, &transitive),
        Err(CompositionError::ReferenceUnavailable(_))
    ));
    let predicate = changed(WORLD, |world| {
        world[1]["urn:example:unknown-property"] = json!([{"@id":"urn:example:entity:First"}]);
    });
    assert!(matches!(
        project_world(PROJECT, &predicate),
        Err(CompositionError::ReferenceUnavailable(_))
    ));
    let subject = changed(WORLD, |world| {
        world[1][SPECIALIZATION] = json!([{"@id":"urn:example:missing-entity"}])
    });
    assert!(matches!(
        project_world(PROJECT, &subject),
        Err(CompositionError::ReferenceUnavailable(_))
    ));
}

#[test]
fn rejects_reachable_entity_instance_collision_even_without_facts() {
    let colliding = changed(WORLD, |world| {
        world[1]["@id"] = json!("urn:example:entity:First");
        world[1].as_object_mut().unwrap().remove(OBSERVED);
    });
    assert!(matches!(
        project_world(PROJECT, &colliding),
        Err(CompositionError::DuplicateIdentity(_))
    ));
    // The conflicting definitions can be separately imported rather than one
    // definition being local to the root. No fact is needed to cause rejection.
    let other = changed(&colliding, |world| {
        world[0]["@id"] = json!("urn:example:scope:other")
    });
    let root_bytes = changed(WORLD, |world| {
        world.as_array_mut().unwrap().truncate(1);
        world[0][IMPORTS] =
            json!([{"@id":"urn:example:scope:project"},{"@id":"urn:example:scope:other"}]);
    });
    let root = source("world", &root_bytes);
    let pin = root.pin.clone();
    let unrelated = source("other", &other);
    assert!(matches!(
        admitted(
            &pin,
            &[
                root,
                source("domain", DOMAIN),
                source("project", PROJECT),
                unrelated.clone()
            ]
        ),
        Err(CompositionError::DuplicateIdentity(_))
    ));
    let selected = source("world", WORLD);
    let pin = selected.pin.clone();
    assert!(
        admitted(
            &pin,
            &[
                selected,
                source("domain", DOMAIN),
                source("project", PROJECT),
                unrelated
            ]
        )
        .is_ok()
    );
}

#[test]
fn exact_bytes_and_pins_checked_before_admission() {
    let root = source("world", WORLD);
    let pins = BTreeMap::new();
    assert_eq!(
        decode_definition(&root.pin, PROJECT, &pins, limits()).unwrap_err(),
        DefinitionGraphError::Pin
    );
    assert_eq!(
        decode_definition(&root.pin, WORLD, &pins, limits()).unwrap_err(),
        DefinitionGraphError::Import
    );
    let wrong = source("wrong", WORLD);
    assert_eq!(
        decode_definition(&wrong.pin, WORLD, &pins, limits()).unwrap_err(),
        DefinitionGraphError::Pin
    );
    let mut bounded = limits();
    bounded.bytes = NonZeroUsize::new(1).unwrap();
    assert_eq!(
        decode_definition(&root.pin, WORLD, &pins, bounded).unwrap_err(),
        DefinitionGraphError::Limit
    );
}

#[test]
fn expanded_profile_refuses_duplicate_keys_unknown_shapes_and_reserved_declarations() {
    let ontology =
        r#"{"@id":"urn:example:scope:bad","@type":["http://www.w3.org/2002/07/owl#Ontology"]}"#;
    let invalid=[
        ontology.replace("\"@id\":", "\"@id\":\"urn:example:scope:bad\",\"@id\":"),
        ontology.replace("\"@type\":", "\"@context\":{},\"@type\":"),
        ontology.replace("\"@type\":", "\"@type\":[],\"@type\":"),
        ontology.replace("\"urn:example:scope:bad\"", "\"_:blank\""),
        ontology.replace("\"@type\":", "\"http://purl.org/dc/terms/requires\":[{\"@id\":\"urn:r\",\"@id\":\"urn:r\"}],\"@type\":"),
        ontology.replace("\"@type\":", "\"http://purl.org/dc/terms/requires\":[{\"@id\":\"urn:r\"}],\"http://purl.org/dc/terms/requires\":[{\"@id\":\"urn:r\"}],\"@type\":"),
        ontology.replace("\"@type\":", "\"http://www.w3.org/2002/07/owl#sameAs\":[{\"@id\":\"urn:r\"}],\"@type\":"),
        format!("{ontology},{ontology}"),
    ];
    for node in invalid {
        let bytes = format!("[{node}]").into_bytes();
        let bad = source("bad", &bytes);
        assert!(decode_definition(&bad.pin, &bytes, &BTreeMap::new(), limits()).is_err());
    }
    for reserved in [
        "http://www.w3.org/2002/07/owl#sameAs",
        "http://www.w3.org/2002/07/owl#equivalentClass",
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
    ] {
        let bytes = changed(DOMAIN, |domain| domain[3]["@id"] = json!(reserved));
        let bad = source("domain", &bytes);
        assert_eq!(
            decode_definition(&bad.pin, &bytes, &BTreeMap::new(), limits()).unwrap_err(),
            DefinitionGraphError::Profile
        );
    }
    let bad_alias = changed(DOMAIN, |domain| {
        domain[1][NOTATION] = json!([{"@value":"A","@language":"en"}])
    });
    let bad = source("domain", &bad_alias);
    assert_eq!(
        decode_definition(&bad.pin, &bad_alias, &BTreeMap::new(), limits()).unwrap_err(),
        DefinitionGraphError::Syntax
    );
}
