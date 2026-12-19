use crate::*;
use sha2::{Digest as _, Sha384};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Display,
};
use veoveo_types::Sha384Digest;

/// The complete, checked finite composition. Read-only access to the resolved
/// declarations allows a native owner to validate and project its own bindings.
#[derive(Debug)]
pub struct Composition {
    root: ScopeId,
    closure: Vec<ResolvedPin>,
    visible: BTreeMap<ScopeId, BTreeSet<ScopeId>>,
    type_names: Index<TypeId>,
    entity_names: Index<EntityId>,
    instance_names: Index<InstanceId>,
    relationship_names: Index<RelationshipId>,
    types: BTreeMap<TypeId, Defined<TypeDefinition>>,
    entities: BTreeMap<EntityId, Defined<EntityDefinition>>,
    instances: BTreeMap<InstanceId, Defined<InstanceDefinition>>,
    relationships: BTreeMap<RelationshipId, Defined<RelationshipDefinition>>,
    facts: BTreeMap<FactId, Fact>,
    requirements: BTreeSet<CapabilityId>,
}

impl Composition {
    pub fn root(&self) -> &ScopeId {
        &self.root
    }
    pub fn closure(&self) -> &[ResolvedPin] {
        &self.closure
    }
    pub fn types(&self) -> &BTreeMap<TypeId, Defined<TypeDefinition>> {
        &self.types
    }
    pub fn entities(&self) -> &BTreeMap<EntityId, Defined<EntityDefinition>> {
        &self.entities
    }
    pub fn instances(&self) -> &BTreeMap<InstanceId, Defined<InstanceDefinition>> {
        &self.instances
    }
    pub fn relationships(&self) -> &BTreeMap<RelationshipId, Defined<RelationshipDefinition>> {
        &self.relationships
    }
    pub fn facts(&self) -> &BTreeMap<FactId, Fact> {
        &self.facts
    }
    pub fn requirements(&self) -> &BTreeSet<CapabilityId> {
        &self.requirements
    }
    pub fn resolve_type(
        &self,
        scope: &ScopeId,
        reference: &Reference<TypeId>,
    ) -> Result<TypeId, CompositionError> {
        self.type_names.resolve(&self.visible, scope, reference)
    }
    pub fn resolve_entity(
        &self,
        scope: &ScopeId,
        reference: &Reference<EntityId>,
    ) -> Result<EntityId, CompositionError> {
        self.entity_names.resolve(&self.visible, scope, reference)
    }
    pub fn resolve_instance(
        &self,
        scope: &ScopeId,
        reference: &Reference<InstanceId>,
    ) -> Result<InstanceId, CompositionError> {
        self.instance_names.resolve(&self.visible, scope, reference)
    }
    pub fn resolve_participant(
        &self,
        scope: &ScopeId,
        id: &ParticipantId,
    ) -> Result<Participant, CompositionError> {
        let unavailable = || CompositionError::ReferenceUnavailable(scope.clone());
        let entity = EntityId::new(id.as_str()).map_err(|_| unavailable())?;
        let instance = InstanceId::new(id.as_str()).map_err(|_| unavailable())?;
        let entity = self.resolve_entity(scope, &Reference::Id(entity)).ok();
        let instance = self.resolve_instance(scope, &Reference::Id(instance)).ok();
        match (entity, instance) {
            (Some(entity), None) => Ok(Participant::Entity(entity)),
            (None, Some(instance)) => Ok(Participant::Instance(instance)),
            (Some(_), Some(_)) => Err(CompositionError::AmbiguousParticipant(id.clone())),
            (None, None) => Err(unavailable()),
        }
    }
    pub fn resolve_relationship(
        &self,
        scope: &ScopeId,
        reference: &Reference<RelationshipId>,
    ) -> Result<RelationshipId, CompositionError> {
        self.relationship_names
            .resolve(&self.visible, scope, reference)
    }
    /// Reflexive on a known type. Unknown identifiers establish no subtyping.
    pub fn is_subtype(&self, actual: &TypeId, expected: &TypeId) -> bool {
        is_subtype(&self.types, actual, expected)
    }
}

struct Closure {
    pins: Vec<ResolvedPin>,
    declarations: BTreeMap<ScopeId, ScopeDeclaration>,
    visible: BTreeMap<ScopeId, BTreeSet<ScopeId>>,
}

/// Resolve only the root's exact imports. The decoder receives the trusted
/// logical pin and already digest-checked bytes; it supplies its format-specific
/// interpretation. Supplied sources outside the closure are never decoded.
pub fn compose<E: Display>(
    root: &ScopePin,
    supplied: &[SourceBytes<'_>],
    available: &BTreeSet<CapabilityId>,
    limits: CompositionLimits,
    decode: impl FnMut(&ScopePin, &[u8]) -> Result<ScopeDeclaration, E>,
) -> Result<Composition, CompositionError> {
    let closure = resolve_closure(root, supplied, limits, decode)?;
    resolve_declarations(
        root.scope.clone(),
        closure,
        available,
        limits.declarations.get(),
    )
}

fn add_bound(
    current: &mut usize,
    additional: usize,
    bound: usize,
    name: &'static str,
) -> Result<(), CompositionError> {
    *current = current
        .checked_add(additional)
        .filter(|total| *total <= bound)
        .ok_or(CompositionError::Limit(name))?;
    Ok(())
}

enum Visit {
    Enter(ScopePin, usize),
    Leave(ScopeId),
}

fn resolve_closure<E: Display>(
    root: &ScopePin,
    supplied: &[SourceBytes<'_>],
    limits: CompositionLimits,
    mut decode: impl FnMut(&ScopePin, &[u8]) -> Result<ScopeDeclaration, E>,
) -> Result<Closure, CompositionError> {
    if supplied.len() > limits.sources.get() {
        return Err(CompositionError::Limit("source count"));
    }
    let mut sources = BTreeMap::new();
    for source in supplied {
        if sources.insert(source.pin.scope.clone(), source).is_some() {
            return Err(CompositionError::DuplicateSource(source.pin.scope.clone()));
        }
    }
    let mut pending = vec![Visit::Enter(root.clone(), 1)];
    let mut active = BTreeSet::new();
    let mut heights = BTreeMap::<ScopeId, usize>::new();
    let mut declarations = BTreeMap::<ScopeId, ScopeDeclaration>::new();
    let mut visible = BTreeMap::new();
    let mut pins = Vec::new();
    let mut bytes = 0;
    let mut weight = 0;
    while let Some(visit) = pending.pop() {
        match visit {
            Visit::Enter(pin, depth) => {
                if depth > limits.depth.get() {
                    return Err(CompositionError::Limit("import depth"));
                }
                let source = sources
                    .get(&pin.scope)
                    .ok_or_else(|| CompositionError::MissingSource(pin.scope.clone()))?;
                if source.pin != pin {
                    return Err(CompositionError::PinMismatch(pin.scope));
                }
                if active.contains(&pin.scope) {
                    return Err(CompositionError::ImportCycle(pin.scope));
                }
                if let Some(height) = heights.get(&pin.scope) {
                    // A diamond can reach a previously resolved dependency on a
                    // longer path. Count that dependency's longest path too.
                    if depth
                        .checked_add(height - 1)
                        .is_none_or(|total| total > limits.depth.get())
                    {
                        return Err(CompositionError::Limit("import depth"));
                    }
                    continue;
                }
                if source.contributors.is_empty() {
                    return Err(CompositionError::MissingContributor(pin.scope));
                }
                add_bound(
                    &mut bytes,
                    source.bytes.len(),
                    limits.bytes.get(),
                    "source bytes",
                )?;
                add_bound(
                    &mut weight,
                    source.contributors.len(),
                    limits.declarations.get(),
                    "declaration count",
                )?;
                if Sha384Digest::from_bytes(Sha384::digest(source.bytes).into())
                    != pin.source.digest
                {
                    return Err(CompositionError::DigestMismatch(pin.scope));
                }
                let mut declaration =
                    decode(&pin, source.bytes).map_err(|error| CompositionError::Decode {
                        scope: pin.scope.clone(),
                        message: error.to_string(),
                    })?;
                if declaration.scope != pin.scope {
                    return Err(CompositionError::ScopeMismatch(pin.scope));
                }
                add_bound(
                    &mut weight,
                    declaration
                        .weight()
                        .ok_or(CompositionError::Limit("declaration count"))?,
                    limits.declarations.get(),
                    "declaration count",
                )?;
                declaration.imports.sort_by(|a, b| a.scope.cmp(&b.scope));
                let mut scope_visibility = BTreeSet::from([pin.scope.clone()]);
                for import in &declaration.imports {
                    if !scope_visibility.insert(import.scope.clone()) {
                        if import.scope == pin.scope {
                            return Err(CompositionError::ImportCycle(pin.scope.clone()));
                        }
                        return Err(CompositionError::DuplicateImport {
                            scope: pin.scope.clone(),
                            import: import.scope.clone(),
                        });
                    }
                }
                active.insert(pin.scope.clone());
                pending.push(Visit::Leave(pin.scope.clone()));
                for import in declaration.imports.iter().rev() {
                    let next = depth
                        .checked_add(1)
                        .ok_or(CompositionError::Limit("import depth"))?;
                    pending.push(Visit::Enter(import.clone(), next));
                }
                visible.insert(pin.scope.clone(), scope_visibility);
                declarations.insert(pin.scope, declaration);
            }
            Visit::Leave(scope) => {
                let declaration = &declarations[&scope];
                let height = declaration
                    .imports
                    .iter()
                    .map(|import| heights[&import.scope])
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or(CompositionError::Limit("import depth"))?;
                heights.insert(scope.clone(), height);
                active.remove(&scope);
                let source = sources[&scope];
                pins.push(ResolvedPin {
                    pin: source.pin.clone(),
                    contributors: source.contributors.clone(),
                });
            }
        }
    }
    Ok(Closure {
        pins,
        declarations,
        visible,
    })
}

#[derive(Debug)]
struct Index<I> {
    scopes: BTreeMap<I, ScopeId>,
    aliases: BTreeMap<(ScopeId, LocalName), I>,
}
impl<I: Clone + Ord + Display> Index<I> {
    fn new() -> Self {
        Self {
            scopes: BTreeMap::new(),
            aliases: BTreeMap::new(),
        }
    }
    fn insert(
        &mut self,
        scope: &ScopeId,
        alias: &LocalName,
        id: &I,
    ) -> Result<(), CompositionError> {
        if self.scopes.insert(id.clone(), scope.clone()).is_some() {
            return Err(CompositionError::DuplicateIdentity(id.to_string()));
        }
        if self
            .aliases
            .insert((scope.clone(), alias.clone()), id.clone())
            .is_some()
        {
            return Err(CompositionError::DuplicateAlias {
                scope: scope.clone(),
                alias: alias.clone(),
            });
        }
        Ok(())
    }
    fn resolve(
        &self,
        visible: &BTreeMap<ScopeId, BTreeSet<ScopeId>>,
        scope: &ScopeId,
        reference: &Reference<I>,
    ) -> Result<I, CompositionError> {
        let unavailable = || CompositionError::ReferenceUnavailable(scope.clone());
        let scopes = visible.get(scope).ok_or_else(unavailable)?;
        match reference {
            Reference::Id(id) => self
                .scopes
                .get(id)
                .filter(|owner| scopes.contains(*owner))
                .map(|_| id.clone())
                .ok_or_else(unavailable),
            Reference::Qualified { scope: owner, name } => {
                if !scopes.contains(owner) {
                    return Err(unavailable());
                }
                self.aliases
                    .get(&(owner.clone(), name.clone()))
                    .cloned()
                    .ok_or_else(unavailable)
            }
            Reference::Name(name) => {
                let mut found = scopes
                    .iter()
                    .filter_map(|owner| self.aliases.get(&(owner.clone(), name.clone())));
                let id = found.next().ok_or_else(unavailable)?;
                if found.next().is_some() {
                    return Err(CompositionError::Ambiguous {
                        scope: scope.clone(),
                        alias: name.clone(),
                    });
                }
                Ok(id.clone())
            }
        }
    }
}

fn alias(
    aliases: &mut BTreeSet<LocalName>,
    scope: &ScopeId,
    name: &LocalName,
) -> Result<(), CompositionError> {
    if !aliases.insert(name.clone()) {
        return Err(CompositionError::DuplicateAlias {
            scope: scope.clone(),
            alias: name.clone(),
        });
    }
    Ok(())
}

fn defined<T>(scope: &ScopeId, alias: &LocalName, definition: T) -> Defined<T> {
    Defined {
        scope: scope.clone(),
        alias: alias.clone(),
        definition,
    }
}

fn check_subtype_cycles(
    types: &BTreeMap<TypeId, Defined<TypeDefinition>>,
) -> Result<(), CompositionError> {
    let mut remaining = BTreeMap::new();
    let mut dependents = BTreeMap::<&TypeId, Vec<&TypeId>>::new();
    let mut ready = BTreeSet::new();
    for (id, term) in types {
        remaining.insert(id, term.definition.parents.len());
        if term.definition.parents.is_empty() {
            ready.insert(id);
        }
        for parent in &term.definition.parents {
            dependents.entry(parent).or_default().push(id);
        }
    }
    let mut count = 0;
    while let Some(id) = ready.pop_first() {
        count += 1;
        for child in dependents.get(id).into_iter().flatten() {
            let value = remaining.get_mut(child).expect("resolved subtype exists");
            *value -= 1;
            if *value == 0 {
                ready.insert(child);
            }
        }
    }
    if count == types.len() {
        Ok(())
    } else {
        Err(CompositionError::SubtypeCycle)
    }
}

fn is_subtype(
    types: &BTreeMap<TypeId, Defined<TypeDefinition>>,
    actual: &TypeId,
    expected: &TypeId,
) -> bool {
    let Some((actual, _)) = types.get_key_value(actual) else {
        return false;
    };
    let mut pending = vec![actual];
    let mut visited = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if id == expected {
            return true;
        }
        if visited.insert(id) {
            pending.extend(&types[id].definition.parents);
        }
    }
    false
}

fn resolve_declarations(
    root: ScopeId,
    closure: Closure,
    available: &BTreeSet<CapabilityId>,
    bound: usize,
) -> Result<Composition, CompositionError> {
    let Closure {
        pins,
        declarations,
        visible,
    } = closure;
    let mut composition = Composition {
        root,
        closure: pins,
        visible,
        type_names: Index::new(),
        entity_names: Index::new(),
        instance_names: Index::new(),
        relationship_names: Index::new(),
        types: BTreeMap::new(),
        entities: BTreeMap::new(),
        instances: BTreeMap::new(),
        relationships: BTreeMap::new(),
        facts: BTreeMap::new(),
        requirements: BTreeSet::new(),
    };
    let mut participant_ids = BTreeSet::new();
    for (scope, declaration) in &declarations {
        let mut aliases = BTreeSet::new();
        for definition in &declaration.types {
            alias(&mut aliases, scope, &definition.alias)?;
            composition
                .type_names
                .insert(scope, &definition.alias, &definition.id)?;
        }
        for definition in &declaration.entities {
            if !participant_ids.insert(definition.id.as_str()) {
                return Err(CompositionError::DuplicateIdentity(
                    definition.id.to_string(),
                ));
            }
            alias(&mut aliases, scope, &definition.alias)?;
            composition
                .entity_names
                .insert(scope, &definition.alias, &definition.id)?;
        }
        for definition in &declaration.instances {
            if !participant_ids.insert(definition.id.as_str()) {
                return Err(CompositionError::DuplicateIdentity(
                    definition.id.to_string(),
                ));
            }
            alias(&mut aliases, scope, &definition.alias)?;
            composition
                .instance_names
                .insert(scope, &definition.alias, &definition.id)?;
        }
        for definition in &declaration.relationships {
            alias(&mut aliases, scope, &definition.alias)?;
            composition
                .relationship_names
                .insert(scope, &definition.alias, &definition.id)?;
        }
        for capability in &declaration.requirements {
            if !available.contains(capability) {
                return Err(CompositionError::MissingCapability {
                    scope: scope.clone(),
                    capability: capability.clone(),
                });
            }
            composition.requirements.insert(capability.clone());
        }
    }
    for (scope, declaration) in &declarations {
        for definition in &declaration.types {
            let parents = definition
                .parents
                .iter()
                .map(|reference| composition.resolve_type(scope, reference))
                .collect::<Result<BTreeSet<_>, _>>()?;
            composition.types.insert(
                definition.id.clone(),
                defined(scope, &definition.alias, TypeDefinition { parents }),
            );
        }
    }
    check_subtype_cycles(&composition.types)?;
    for (scope, declaration) in &declarations {
        for definition in &declaration.entities {
            let types = definition
                .types
                .iter()
                .map(|reference| composition.resolve_type(scope, reference))
                .collect::<Result<BTreeSet<_>, _>>()?;
            if types.is_empty() {
                return Err(CompositionError::UntypedEntity(definition.id.clone()));
            }
            composition.entities.insert(
                definition.id.clone(),
                defined(scope, &definition.alias, EntityDefinition { types }),
            );
        }
        for definition in &declaration.instances {
            let entity = composition.resolve_entity(scope, &definition.entity)?;
            composition.instances.insert(
                definition.id.clone(),
                defined(scope, &definition.alias, InstanceDefinition { entity }),
            );
        }
        for definition in &declaration.relationships {
            let relationship = resolve_relationship(&composition, scope, definition)?;
            composition.relationships.insert(
                definition.id.clone(),
                defined(scope, &definition.alias, relationship),
            );
        }
    }
    let mut occupied_keys = BTreeSet::new();
    let mut key_weight = 0;
    for (scope, declaration) in &declarations {
        for declaration in &declaration.facts {
            let fact = resolve_fact(&composition, scope, declaration)?;
            for key in &composition.relationships[&fact.relationship]
                .definition
                .keys
            {
                add_bound(
                    &mut key_weight,
                    key.len()
                        .checked_add(1)
                        .ok_or(CompositionError::Limit("relationship keys"))?,
                    bound,
                    "relationship keys",
                )?;
                let values = key
                    .iter()
                    .map(|name| {
                        fact.assignments[name]
                            .first()
                            .expect("single-valued key")
                            .clone()
                    })
                    .collect::<Vec<_>>();
                if !occupied_keys.insert((fact.relationship.clone(), key.clone(), values)) {
                    return Err(CompositionError::DuplicateRelationshipKey {
                        relationship: fact.relationship.clone(),
                        fact: declaration.id.clone(),
                    });
                }
            }
            if composition
                .facts
                .insert(declaration.id.clone(), fact)
                .is_some()
            {
                return Err(CompositionError::DuplicateIdentity(
                    declaration.id.to_string(),
                ));
            }
        }
    }
    Ok(composition)
}

fn resolve_relationship(
    composition: &Composition,
    scope: &ScopeId,
    declaration: &RelationshipDeclaration,
) -> Result<RelationshipDefinition, CompositionError> {
    let invalid = || CompositionError::InvalidRoles(declaration.id.clone());
    let mut roles = BTreeMap::new();
    for role in &declaration.roles {
        if role.max.is_some_and(|max| max < role.min) {
            return Err(invalid());
        }
        let target = composition.resolve_type(scope, &role.target)?;
        if roles
            .insert(
                role.name.clone(),
                RoleDefinition {
                    kind: role.kind,
                    target,
                    min: role.min,
                    max: role.max,
                },
            )
            .is_some()
        {
            return Err(invalid());
        }
    }
    if roles.is_empty() {
        return Err(invalid());
    }
    let mut keys = BTreeSet::new();
    for key in &declaration.keys {
        if key.is_empty()
            || key.iter().any(|name| {
                roles
                    .get(name)
                    .is_none_or(|role| role.min != 1 || role.max != Some(1))
            })
            || !keys.insert(key.clone())
        {
            return Err(invalid());
        }
    }
    Ok(RelationshipDefinition { roles, keys })
}

fn resolve_fact(
    composition: &Composition,
    scope: &ScopeId,
    declaration: &FactDeclaration,
) -> Result<Fact, CompositionError> {
    let invalid = || CompositionError::InvalidFact(declaration.id.clone());
    let relationship = composition.resolve_relationship(scope, &declaration.relationship)?;
    let roles = &composition.relationships[&relationship].definition.roles;
    let mut assignments = BTreeMap::new();
    for assignment in &declaration.assignments {
        let role = roles.get(&assignment.role).ok_or_else(invalid)?;
        let mut participants = BTreeSet::new();
        for participant in &assignment.participants {
            let participant = match participant {
                ParticipantReference::Entity(reference) => {
                    Participant::Entity(composition.resolve_entity(scope, reference)?)
                }
                ParticipantReference::Instance(reference) => {
                    Participant::Instance(composition.resolve_instance(scope, reference)?)
                }
                ParticipantReference::Identity(id) => composition.resolve_participant(scope, id)?,
            };
            let entity = match &participant {
                Participant::Entity(id) if role.kind != RoleKind::Instance => id,
                Participant::Instance(id) if role.kind != RoleKind::Entity => {
                    &composition.instances[id].definition.entity
                }
                _ => return Err(invalid()),
            };
            if !composition.entities[entity]
                .definition
                .types
                .iter()
                .any(|actual| composition.is_subtype(actual, &role.target))
                || !participants.insert(participant)
            {
                return Err(invalid());
            }
        }
        if assignments
            .insert(assignment.role.clone(), participants)
            .is_some()
        {
            return Err(invalid());
        }
    }
    for (name, role) in roles {
        let participants = assignments.entry(name.clone()).or_default();
        let count = u32::try_from(participants.len()).map_err(|_| invalid())?;
        if count < role.min || role.max.is_some_and(|max| count > max) {
            return Err(invalid());
        }
    }
    Ok(Fact {
        scope: scope.clone(),
        relationship,
        assignments,
    })
}
