# Embedded Rhai

`veoveo-rhai` prepares a bounded [Rhai engine](https://docs.rs/rhai/1.27.0/rhai/struct.Engine.html)
and checks source for a host. It has no listener, persistence, identity, clock
or network client. The program embedding it decides which inputs a caller
can use, registers its native types and functions and applies effects.

## Profiles

The same typed profile is available to a host and to a reader of its
contract. With default features disabled, the crate exposes the profile
and its structural validation without pulling in an interpreter. The
optional `schema` feature derives JSON Schema for these data types. The
`pins` feature adds typed immutable module pins without the interpreter.
The `engine` feature supplies binding inspection, configuration and validation.
The `receipts` feature adds pinned modules and evidence. A native host can
retain the engine alone. MCP declarations and transport stay in the SDK.

A profile gives a qualified name to one set of limits and capabilities.
Each phase has an explicit, nonzero limit on source bytes, operations, call
levels, expression and function-expression depths, collection sizes and
string bytes. Derive the reported limits from the same values used to
configure execution. Conversions to engine types are checked. A zero that
would turn off a bound is invalid. The host may narrow a budget between
phases. A callback receives only the functions and data of its own phase.
Represent a top-level script and a named function of a specified arity
separately. The host declares required and optional entries and any
mutually exclusive alternatives. Do not invent a function for the body
of a top-level script.

Build with the clock disabled. Start with a static resolver, bounded
collections, no external output and the host's declared missing-property
policy. Apply the host's binding registration to the engine used to generate
its signatures and type metadata. Keep the registration and the invocation
of an effect separate. A host can also adapt an engine whose native owner
already installs its bindings, using the owner's signature and compilation
interfaces without replacing its execution rules.

Interpret generated binding metadata in one shared data-only reader.
Use the same namespace, function name, public visibility and arity rules
for engine capture and for a consumer checking a published profile. Reject
malformed function, module or custom-type entries. Preserve the original
metadata for native documentation, including overload signatures.
An interpreter-free client can check the advertised host bindings. The
engine also checks its built-ins, which need not appear in host documentation.

## Validation and admission

Check source byte length before parsing. Compile for validation with
optimization disabled. Walk the syntax tree without evaluating the script,
initializing modules or calling native functions. Check the host's required
and optional entry points by name and arity, including wrong overloads of an
optional entry point. Check statically known function calls against the
registered bindings, local functions and explicitly available modules.
Restrict effects by the phases that can reach a call, including calls through
helpers. An unresolved target cannot establish permission to perform an
effect. Report the phase, source position when available and the reason for
failure. Keep evaluation and authorization errors distinct from diagnostics.

Disable dynamic code evaluation. An entry that can cause effects cannot
use a computed call target to escape static phase checks. Refuse dynamic
dispatch in such profiles unless the native host confines every possible
target to its allowed phase. Bound the walk of helper functions, including
cycles. Check method receivers when counting accepted arguments. Report
the limits of type checking where a runtime value decides an overload.

Validation describes what the source and profile establish statically. The
host checks dynamically typed values, capabilities and current authority at
admission and verifies the actual typed result before applying an effect.
For a program with several phases, make setup-only operations inaccessible
in deterministic phases even if validation was skipped by a caller.

## Modules and reproducibility

An engine either forbids imports or consumes an explicit closure of pinned
modules. The host resolves the sources under its own access rules. Pass only
qualified identities, immutable revision identifiers, expected content
digests and bounded source bytes. Reject duplicate identities, mismatches,
unresolved dependencies, cycles, dynamic import targets and excess depth,
count or total bytes before initialization. Resolve static imports in
dependency order with a stable tie break. Use Rhai's static resolver for
admitted modules. Do not search the filesystem or fetch a missing module.
Only admission may initialize a module, with no access to host effects.

The engine and static-check interface can be embedded without Veoveo
identity or persistence crates. The optional receipts feature adds typed
SHA-384 source and interface digests, compiled module closures and their
immutable pins. The native owner supplies the engine revision selected by
its build inputs and an effect-free module engine for initialization.

Retain the engine and profile identities, the configured limits, a digest
of the registered interface, the script digest and the exact ordered
module references with their revisions and digests. Follow the [digest
convention](../../docs/CONVENTIONS.md#identifiers-times-and-digests). The
host binds these inputs to its accepted values and native execution record.
An input digest confers no authority. A new admission checks its sources
again. Replaying an execution uses the admitted identities, never a moving
reference.
