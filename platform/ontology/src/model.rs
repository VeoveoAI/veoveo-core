use crate::{
    CapabilityId, EntityId, FactId, InstanceId, LocalName, ParticipantId, RelationshipId, ScopeId,
    ScopePin, TypeId,
};
use std::collections::{BTreeMap, BTreeSet};

/// A host-decoded semantic reference. The lookup is limited to the declaring
/// scope and its direct imports, even when the dependency closure is larger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference<I> {
    Id(I),
    Name(LocalName),
    Qualified { scope: ScopeId, name: LocalName },
}

#[derive(Debug, Clone)]
pub struct TypeDeclaration {
    pub id: TypeId,
    pub alias: LocalName,
    pub parents: Vec<Reference<TypeId>>,
}

#[derive(Debug, Clone)]
pub struct EntityDeclaration {
    pub id: EntityId,
    pub alias: LocalName,
    pub types: Vec<Reference<TypeId>>,
}

#[derive(Debug, Clone)]
pub struct InstanceDeclaration {
    pub id: InstanceId,
    pub alias: LocalName,
    pub entity: Reference<EntityId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleKind {
    Entity,
    Instance,
    Either,
}

#[derive(Debug, Clone)]
pub struct RoleDeclaration {
    pub name: LocalName,
    pub kind: RoleKind,
    pub target: Reference<TypeId>,
    pub min: u32,
    pub max: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct RelationshipDeclaration {
    pub id: RelationshipId,
    pub alias: LocalName,
    pub roles: Vec<RoleDeclaration>,
    pub keys: Vec<BTreeSet<LocalName>>,
}

#[derive(Debug, Clone)]
pub enum ParticipantReference {
    Entity(Reference<EntityId>),
    Instance(Reference<InstanceId>),
    /// An authoring format identifies a participant by IRI without a kind.
    /// Resolve it to exactly one visible entity or instance.
    Identity(ParticipantId),
}

#[derive(Debug, Clone)]
pub struct RoleAssignment {
    pub role: LocalName,
    pub participants: Vec<ParticipantReference>,
}

#[derive(Debug, Clone)]
pub struct FactDeclaration {
    pub id: FactId,
    pub relationship: Reference<RelationshipId>,
    pub assignments: Vec<RoleAssignment>,
}

/// Internal typed declarations supplied by the host's authoring-format decoder.
/// These structs define no on-disk authoring format.
#[derive(Debug, Clone)]
pub struct ScopeDeclaration {
    pub scope: ScopeId,
    pub imports: Vec<ScopePin>,
    pub types: Vec<TypeDeclaration>,
    pub entities: Vec<EntityDeclaration>,
    pub instances: Vec<InstanceDeclaration>,
    pub relationships: Vec<RelationshipDeclaration>,
    pub facts: Vec<FactDeclaration>,
    pub requirements: Vec<CapabilityId>,
}

impl ScopeDeclaration {
    pub fn new(scope: ScopeId) -> Self {
        Self {
            scope,
            imports: vec![],
            types: vec![],
            entities: vec![],
            instances: vec![],
            relationships: vec![],
            facts: vec![],
            requirements: vec![],
        }
    }

    /// Count nested references and role declarations as well as top-level
    /// declarations, so a single fact cannot bypass the composition bound.
    pub(crate) fn weight(&self) -> Option<usize> {
        let mut count = 0usize;
        for size in [
            self.imports.len(),
            self.types.len(),
            self.entities.len(),
            self.instances.len(),
            self.relationships.len(),
            self.facts.len(),
            self.requirements.len(),
        ] {
            count = count.checked_add(size)?;
        }
        for definition in &self.types {
            count = count.checked_add(definition.parents.len())?;
        }
        for entity in &self.entities {
            count = count.checked_add(entity.types.len())?;
        }
        for relationship in &self.relationships {
            count = count
                .checked_add(relationship.roles.len())?
                .checked_add(relationship.keys.len())?;
            for key in &relationship.keys {
                count = count.checked_add(key.len())?;
            }
        }
        for fact in &self.facts {
            count = count.checked_add(fact.assignments.len())?;
            for assignment in &fact.assignments {
                count = count.checked_add(assignment.participants.len())?;
            }
        }
        Some(count)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defined<T> {
    /// The declaring scope locates the exact source in the returned closure.
    pub scope: ScopeId,
    pub alias: LocalName,
    pub definition: T,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDefinition {
    pub parents: BTreeSet<TypeId>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityDefinition {
    pub types: BTreeSet<TypeId>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceDefinition {
    pub entity: EntityId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleDefinition {
    pub kind: RoleKind,
    pub target: TypeId,
    pub min: u32,
    pub max: Option<u32>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationshipDefinition {
    pub roles: BTreeMap<LocalName, RoleDefinition>,
    pub keys: BTreeSet<BTreeSet<LocalName>>,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Participant {
    Entity(EntityId),
    Instance(InstanceId),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub scope: ScopeId,
    pub relationship: RelationshipId,
    pub assignments: BTreeMap<LocalName, BTreeSet<Participant>>,
}
