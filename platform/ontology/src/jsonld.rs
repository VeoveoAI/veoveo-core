//! A finite, expanded JSON-LD definition graph profile. No general JSON-LD
//! processing or fetching is required. Composition remains the authority for
//! scope visibility, references, type constraints and relationship keys.
use crate::*;
use iri_string::types::IriStr;
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor},
};
use sha2::{Digest as _, Sha384};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};
use veoveo_types::Sha384Digest;

const ONTOLOGY: &str = "http://www.w3.org/2002/07/owl#Ontology";
const IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";
const REQUIRES: &str = "http://purl.org/dc/terms/requires";
const OWL_CLASS: &str = "http://www.w3.org/2002/07/owl#Class";
const RDFS_CLASS: &str = "http://www.w3.org/2000/01/rdf-schema#Class";
const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
const NOTATION: &str = "http://www.w3.org/2004/02/skos/core#notation";
const INDIVIDUAL: &str = "http://www.w3.org/2002/07/owl#NamedIndividual";
const SPECIALIZATION: &str = "http://www.w3.org/ns/prov#specializationOf";
const PROPERTY: &str = "http://www.w3.org/2002/07/owl#ObjectProperty";
const FUNCTIONAL: &str = "http://www.w3.org/2002/07/owl#FunctionalProperty";
const INVERSE_FUNCTIONAL: &str = "http://www.w3.org/2002/07/owl#InverseFunctionalProperty";
const DOMAIN: &str = "http://www.w3.org/2000/01/rdf-schema#domain";
const RANGE: &str = "http://www.w3.org/2000/01/rdf-schema#range";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DefinitionGraphError {
    #[error("invalid expanded definition graph JSON")]
    Syntax,
    #[error("unsupported or inconsistent definition graph statement")]
    Profile,
    #[error("definition graph does not match its exact scope and source pin")]
    Pin,
    #[error("an imported scope has no matching supplied pin")]
    Import,
    #[error("definition graph exceeds its configured bound")]
    Limit,
}
use DefinitionGraphError as Error;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdValue {
    #[serde(rename = "@id")]
    id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StringValue {
    #[serde(rename = "@value")]
    value: String,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum PropertyValue {
    Id(IdValue),
    String(StringValue),
}

struct Node {
    id: String,
    types: BTreeSet<String>,
    properties: BTreeMap<String, Vec<PropertyValue>>,
}

// Deserialize directly into the profile, preserving duplicate-key detection
// at every object. A generic JSON Value would silently collapse those keys.
impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NodeVisitor;
        impl<'de> Visitor<'de> for NodeVisitor {
            type Value = Node;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an expanded identified definition node")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
                let mut id = None;
                let mut types = None;
                let mut properties = BTreeMap::new();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "@id" if id.is_none() => id = Some(map.next_value::<String>()?),
                        "@type" if types.is_none() => {
                            let values = map.next_value::<Vec<String>>()?;
                            let count = values.len();
                            let unique = values.into_iter().collect::<BTreeSet<_>>();
                            if unique.len() != count || unique.is_empty() {
                                return Err(de::Error::custom("invalid node type set"));
                            }
                            types = Some(unique);
                        }
                        "@id" | "@type" => return Err(de::Error::custom("duplicate node key")),
                        _ => {
                            if !absolute(&key) || properties.contains_key(&key) {
                                return Err(de::Error::custom("invalid or duplicate property key"));
                            }
                            let values = map.next_value::<Vec<PropertyValue>>()?;
                            properties.insert(key, values);
                        }
                    }
                }
                let id = id.ok_or_else(|| de::Error::missing_field("@id"))?;
                let types = types.ok_or_else(|| de::Error::missing_field("@type"))?;
                if !absolute(&id) || types.iter().any(|value| !absolute(value)) {
                    return Err(de::Error::custom("invalid definition IRI"));
                }
                Ok(Node {
                    id,
                    types,
                    properties,
                })
            }
        }
        deserializer.deserialize_map(NodeVisitor)
    }
}

fn absolute(value: &str) -> bool {
    value.len() <= 4096 && IriStr::new(value).is_ok()
}

fn reserved(value: &str) -> bool {
    value.starts_with("http://www.w3.org/2002/07/owl#")
        || value.starts_with("http://www.w3.org/1999/02/22-rdf-syntax-ns#")
        || value.starts_with("http://www.w3.org/2000/01/rdf-schema#")
        || matches!(value, REQUIRES | NOTATION | SPECIALIZATION)
}

fn local(value: &str) -> Result<LocalName, Error> {
    LocalName::new(value).map_err(|_| Error::Profile)
}

fn refs(values: Vec<PropertyValue>) -> Result<Vec<String>, Error> {
    let mut result = BTreeSet::new();
    for value in values {
        match value {
            PropertyValue::Id(IdValue { id }) if absolute(&id) => {
                if !result.insert(id) {
                    return Err(Error::Profile);
                }
            }
            _ => return Err(Error::Profile),
        }
    }
    if result.is_empty() {
        return Err(Error::Profile);
    }
    Ok(result.into_iter().collect())
}

impl Node {
    fn only_types(&self, allowed: &[&str]) -> bool {
        self.types
            .iter()
            .all(|value| allowed.contains(&value.as_str()))
    }
    fn take_refs(&mut self, property: &str) -> Result<Vec<String>, Error> {
        self.properties
            .remove(property)
            .map(refs)
            .transpose()
            .map(Option::unwrap_or_default)
    }
    fn one_ref(&mut self, property: &str) -> Result<String, Error> {
        let mut values = self.take_refs(property)?;
        if values.len() != 1 {
            return Err(Error::Profile);
        }
        Ok(values.pop().expect("one checked reference"))
    }
    fn alias(&mut self) -> Result<LocalName, Error> {
        match self.properties.remove(NOTATION).as_deref() {
            Some([PropertyValue::String(StringValue { value })]) => local(value),
            _ => Err(Error::Profile),
        }
    }
    fn finish(&self) -> Result<(), Error> {
        if self.properties.is_empty() {
            Ok(())
        } else {
            Err(Error::Profile)
        }
    }
}

fn type_reference(id: String) -> Result<Reference<TypeId>, Error> {
    if reserved(&id) {
        return Err(Error::Profile);
    }
    Ok(Reference::Id(TypeId::new(id).map_err(|_| Error::Profile)?))
}

/// Translate the documented expanded graph into the ordinary typed scope
/// declarations. `pins` is the trusted source adapter's exact scope map. The
/// graph provides import IRIs, never a transport location or revision claim.
/// This function can be used directly from the `compose` decode callback.
pub fn decode_definition(
    pin: &ScopePin,
    bytes: &[u8],
    pins: &BTreeMap<ScopeId, ScopePin>,
    limits: CompositionLimits,
) -> Result<ScopeDeclaration, DefinitionGraphError> {
    if bytes.len() > limits.bytes.get() || pins.len() > limits.sources.get() {
        return Err(Error::Limit);
    }
    if Sha384Digest::from_bytes(Sha384::digest(bytes).into()) != pin.source.digest {
        return Err(Error::Pin);
    }
    let nodes: Vec<Node> = serde_json::from_slice(bytes).map_err(|_| Error::Syntax)?;
    if nodes.len() > limits.declarations.get() {
        return Err(Error::Limit);
    }
    let mut seen = BTreeSet::new();
    let mut ontology = false;
    let mut declaration = ScopeDeclaration::new(pin.scope.clone());
    for mut node in nodes {
        if reserved(&node.id) || !seen.insert(node.id.clone()) {
            return Err(Error::Profile);
        }
        if node.types.contains(ONTOLOGY) {
            if ontology || node.id != pin.scope.as_str() || !node.only_types(&[ONTOLOGY]) {
                return Err(Error::Pin);
            }
            ontology = true;
            for import in node.take_refs(IMPORTS)? {
                let scope = ScopeId::new(import).map_err(|_| Error::Profile)?;
                let imported = pins
                    .get(&scope)
                    .filter(|pin| pin.scope == scope)
                    .ok_or(Error::Import)?;
                declaration.imports.push(imported.clone());
            }
            declaration.requirements = node
                .take_refs(REQUIRES)?
                .into_iter()
                .map(|id| CapabilityId::new(id).map_err(|_| Error::Profile))
                .collect::<Result<_, _>>()?;
            node.finish()?;
        } else if node.types.contains(OWL_CLASS) || node.types.contains(RDFS_CLASS) {
            if !node.only_types(&[OWL_CLASS, RDFS_CLASS]) {
                return Err(Error::Profile);
            }
            declaration.types.push(TypeDeclaration {
                id: TypeId::new(node.id.clone()).map_err(|_| Error::Profile)?,
                alias: node.alias()?,
                parents: node
                    .take_refs(SUBCLASS)?
                    .into_iter()
                    .map(type_reference)
                    .collect::<Result<_, _>>()?,
            });
            node.finish()?;
        } else if node.types.contains(PROPERTY) {
            if !node.only_types(&[PROPERTY, FUNCTIONAL, INVERSE_FUNCTIONAL]) {
                return Err(Error::Profile);
            }
            let mut keys = vec![];
            let subject = local("subject")?;
            let object = local("object")?;
            if node.types.contains(FUNCTIONAL) {
                keys.push(BTreeSet::from([subject.clone()]));
            }
            if node.types.contains(INVERSE_FUNCTIONAL) {
                keys.push(BTreeSet::from([object.clone()]));
            }
            let role = |name, target| {
                Ok::<_, Error>(RoleDeclaration {
                    name,
                    kind: RoleKind::Either,
                    target: type_reference(target)?,
                    min: 1,
                    max: Some(1),
                })
            };
            declaration.relationships.push(RelationshipDeclaration {
                id: RelationshipId::new(node.id.clone()).map_err(|_| Error::Profile)?,
                alias: node.alias()?,
                roles: vec![
                    role(subject, node.one_ref(DOMAIN)?)?,
                    role(object, node.one_ref(RANGE)?)?,
                ],
                keys,
            });
            node.finish()?;
        } else if node.types.remove(INDIVIDUAL) {
            let alias = node.alias()?;
            if node.properties.contains_key(SPECIALIZATION) {
                if !node.types.is_empty() {
                    return Err(Error::Profile);
                }
                declaration.instances.push(InstanceDeclaration {
                    id: InstanceId::new(node.id.clone()).map_err(|_| Error::Profile)?,
                    alias,
                    entity: Reference::Id(
                        EntityId::new(node.one_ref(SPECIALIZATION)?).map_err(|_| Error::Profile)?,
                    ),
                });
            } else {
                if node.types.is_empty() {
                    return Err(Error::Profile);
                }
                declaration.entities.push(EntityDeclaration {
                    id: EntityId::new(node.id.clone()).map_err(|_| Error::Profile)?,
                    alias,
                    types: std::mem::take(&mut node.types)
                        .into_iter()
                        .map(type_reference)
                        .collect::<Result<_, _>>()?,
                });
            }
            for (predicate, values) in node.properties {
                if reserved(&predicate) {
                    return Err(Error::Profile);
                }
                for object in refs(values)? {
                    if declaration.facts.len() >= limits.declarations.get() {
                        return Err(Error::Limit);
                    }
                    declaration
                        .facts
                        .push(fact(&pin.scope, &node.id, &predicate, &object)?);
                }
            }
        } else {
            return Err(Error::Profile);
        }
    }
    if !ontology {
        return Err(Error::Pin);
    }
    if declaration
        .weight()
        .is_none_or(|weight| weight > limits.declarations.get())
    {
        return Err(Error::Limit);
    }
    Ok(declaration)
}

fn fact(
    scope: &ScopeId,
    subject: &str,
    predicate: &str,
    object: &str,
) -> Result<FactDeclaration, Error> {
    let bytes = serde_json::to_vec(&[scope.as_str(), subject, predicate, object])
        .map_err(|_| Error::Profile)?;
    let digest = Sha384Digest::from_bytes(Sha384::digest(bytes).into());
    let assignment = |name, id| {
        Ok::<_, Error>(RoleAssignment {
            role: local(name)?,
            participants: vec![ParticipantReference::Identity(
                ParticipantId::new(id).map_err(|_| Error::Profile)?,
            )],
        })
    };
    Ok(FactDeclaration {
        id: FactId::new(digest.to_string()).map_err(|_| Error::Profile)?,
        relationship: Reference::Id(RelationshipId::new(predicate).map_err(|_| Error::Profile)?),
        assignments: vec![
            assignment("subject", subject)?,
            assignment("object", object)?,
        ],
    })
}
