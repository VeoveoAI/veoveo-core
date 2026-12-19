# Scoped definitions

`veoveo-ontology` resolves an explicitly supplied set of definitions for one
use. It is an in-process library. It has no store, discovery service, network
client, policy engine or implicit global scope. The caller obtains source bytes
under current authority, translates its supported authoring profile into
typed declarations and supplies the capabilities available for this use.

## Identity

Use absolute [IRIs](https://www.rfc-editor.org/rfc/rfc3987) for terms.
Compare expanded identifiers, never labels. A type, an entity of that type,
a source revision and a local instance have distinct types in the interface.
Two instances may share a type. Entity and instance identifiers cannot collide
anywhere in the admitted dependency closure. Separate scopes may use the
same local name for distinct identifiers. A local alias does not create a new
type.
A declaration includes its source identity and the defining scope. The
consumer supplies a stable authority for installation-local identifiers.

Each scope has an identity and an exact source pin. An import names one
scope, an immutable revision and a digest of the bytes that declared it.
Check pins against the resolved bytes using the [digest
convention](../../docs/CONVENTIONS.md#identifiers-times-and-digests).
Preserve contributor identities when the source was composed. Do not resolve
a branch, network location or current revision in the library.
Let the host decode declarations from the checked bytes. Do not accept
an unrelated decoded declaration alongside a caller-asserted digest.

## Reading a definition graph

The optional `jsonld` feature accepts a small profile of
[expanded JSON-LD 1.1](https://www.w3.org/TR/json-ld11/#expanded-document-form).
Use an array of explicitly identified nodes, absolute IRIs, arrays for
properties, and `@id` references. Require a unique identifier for each
node and reject duplicate object keys. There is no context processing,
network resolution, blank node allocation or arbitrary code evaluation.
Reject out-of-profile constructs and unsupported semantic statements. The OWL,
RDF and RDFS structural namespaces are reserved. An author cannot redefine
an unsupported structural predicate as an ordinary relationship.
An application that needs a more expressive format can supply its own
decoder to the same composition API.

- One [OWL ontology](https://www.w3.org/TR/owl2-mapping-to-rdf/) names
  the scope. Its `owl:imports` references identify directly imported
  scopes. Resolve each against the host's supplied exact pins, never a
  URL fetch. Use [dcterms:requires](https://www.dublincore.org/specifications/dublin-core/dcmi-terms/#requires)
  on the ontology to name required capabilities.
- A class uses `owl:Class` or `rdfs:Class` and optional
  [rdfs:subClassOf](https://www.w3.org/TR/rdf-schema/#ch_subclassof).
  Use one [skos:notation](https://www.w3.org/TR/skos-reference/#notations)
  string as each declaration's local name. A notation cannot override
  an identifier. Use the same naming rule for properties and individuals.
- A named individual with one or more declared classes denotes an entity.
  A named individual with one
  [prov:specializationOf](https://www.w3.org/TR/prov-o/#specializationOf)
  reference denotes a local instance of that entity. The instance uses
  its entity's types. Give distinct instances distinct identifiers.
- An `owl:ObjectProperty` with one `rdfs:domain` and one `rdfs:range`
  defines a binary relationship. Its `subject` and `object` roles each
  have exactly one participant per fact. An additional
  `owl:FunctionalProperty` type makes the subject a key. An
  `owl:InverseFunctionalProperty` type makes the object a key. A property
  assertion on an individual supplies a directed fact. Resolve each
  participant to exactly one visible entity or instance. Reject ambiguous
  identities. Derive its fact identifier from the SHA-384 digest of the
  UTF-8 JSON array of scope, subject, predicate and object IRIs in that
  order, serialized without whitespace. Use the digest spelling in the
  [identifier convention](../../docs/CONVENTIONS.md#identifiers-times-and-digests).
  Reordering declarations must preserve fact identity.

Admission checks the complete selected inputs under these local rules.
For example, two different objects for a functional property are a
conflict. Do not merge them or assume
that missing statements established absence outside the supplied graph.
The owner keeps the source bytes and bindings. The profile does not
interpret a relationship as a native effect.

## Resolution

Start at a designated root. Traverse only its declared dependencies. Bound
the source count, total bytes, depth and declaration count before producing
a result. Detect cycles, missing or inconsistent pins, duplicate aliases and
incompatible redefinitions. A diamond import may share a definition with the
same identity, meaning and source. Keep one canonical dependency in that
case. Supplied but unreachable sources cannot add a name or a requirement.

Resolve a reference in its declaring scope and its explicit imports. Resolve
an unqualified reference only if it has exactly one meaning. Qualifying a
reference can select an imported definition, never one outside that scope.
Check entity types, subtype cycles, relationship targets, role multiplicity
and required capabilities before returning the composition. Native owners
validate the projection onto their own types, phases, units and operations.
Declaring a capability requirement neither implements nor authorizes it.

Check both the number of participants assigned to a role in one fact and
any declared keys across the facts of a relationship. A key names one or
more required, single-valued roles. A given participant tuple identifies
at most one fact of that relationship. This expresses a many-to-one
constraint with a key on its determining role. A one-to-one relationship
has a key in each direction. Distinct fact identifiers cannot hide a
violation of either key.

Return the resolved identities and the ordered closure of source pins. The
same inputs yield the same result regardless of source enumeration order.
The host records that closure and any native output evidence with the
operation. A local scope disappears when the composition is dropped. A
retained result is interpreted by resolving its exact closure again under
current access. A consuming operation must preserve the original
interpretation for inherited facts. Publishing a definition into a broader
scope is a separate authorized source change.
