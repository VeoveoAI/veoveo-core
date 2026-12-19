# veoveo-core

veoveo-core holds the protocol-independent platform libraries that Veoveo components
compile against: shared types and macros, the PostgreSQL kernel, identity, durable
Tasks and the audit log. It runs no service, depends on no MCP library and names no
server. Components consume its crates as Git dependencies, every core crate pinned to
one revision of this repository.

## Crates

| Path | Crate | Contents |
|---|---|---|
| `platform/types` | `veoveo-types` | Identifiers, vocabularies, resource addresses and shared scalar types |
| `platform/macros` | `veoveo-macros` | The `id`, `resource_address`, `Vocabulary` and `embedded_document!` macros |
| `platform/skills` | `veoveo-skills` | Skills a crate embeds at build time or a host loads from its configuration: bytes, SHA-256, sizes and frontmatter as JSON |
| `platform/store` | `veoveo-store` | PostgreSQL access: the connection pool, kernel and identity migrations, process instances, singletons, change notifications, registered servers' roles and schemas, keyset pages and batched maintenance |
| `platform/jose` | `veoveo-jose` | Compact JWS signed with ML-DSA-87, RFC 7638 key thumbprints and registered-claim checks |
| `platform/oauth` | `veoveo-oauth` | ML-DSA-87 client-assertion signing |
| `platform/ontology` | `veoveo-ontology` | Scoped definition composition, checked source pins and resolved typed declarations |
| `platform/rhai` | `veoveo-rhai` | Embedded Rhai profiles, bounded engines, source validation and pinned module composition |
| `platform/http` | `veoveo-http` | Shared HTTP admission |
| `platform/task` | `veoveo-task` | Durable Tasks in PostgreSQL: claims, recovery, durable steps, operations parked on providers, owner reads, inputs, subscriptions and retention |
| `platform/task/contract` | `veoveo-task-contract` | The Task vocabulary |
| `platform/audit` | `veoveo-audit` | The audit log in PostgreSQL: group-committed appends, partition-scoped reads and change streams, the singleton sealer, signed blocks, export, retention and verification |
| `platform/audit/contract` | `veoveo-audit-contract` | The audit record envelope after NIST SP 800-53 AU-3 with its OCSF 1.9 mapping, owner-declared classes and reason codes, blocks and reader types, and the append inside a caller's PostgreSQL transaction |
| `platform/usage` | `veoveo-usage` | The usage ledger in PostgreSQL: confined kind declarations and appends inside a caller's transaction, idempotent records in FOCUS 1.4 columns, Task costs and daily totals |
| `platform/usage/contract` | `veoveo-usage-contract` | Usage kinds, FOCUS units and categories, exact quantities and amounts, and record drafts |
| `platform/installation/contract` | `veoveo-installation-contract` | The component lock that pins each component an installation runs to a repository and Git revision, and each image it builds to a digest |
| `testing/fixtures` | `veoveo-fixtures` | Test fixtures for consuming repositories: a disposable PostgreSQL database and the database conformance checks |

Core names no protocol method, server or domain. The Rust MCP layer, including hosting,
the client servers use to call each other and the server registration protocol, lives
in [`veoveo-hub-sdk`](https://github.com/VeoveoAI/veoveo-hub-sdk). Each server
publishes its own contract through its crate's `contract` feature, and each owner
declares its audit classes and details. The core boundary test fails the gate when a
core crate depends on rmcp or on a `veoveo-mcp-*`, `veoveo-sdk-*` or `veoveo-service-*`
crate.

## Conventions

Every name and format in Veoveo repositories follows a published standard or
[`docs/CONVENTIONS.md`](docs/CONVENTIONS.md).

## Gate

```sh
docker build --target check .
```

The check stage first applies the kernel migrations to a scratch PostgreSQL database
and runs `cargo sqlx prepare --workspace --check`, so query metadata in `.sqlx` that no
longer matches the queries fails the gate. It then runs `cargo fmt`, `cargo clippy`
with every feature, `cargo deny`, `cargo hack` with each feature on its own, and `cargo
nextest` with every feature, so feature-gated suites such as the database conformance
checks run too. The same commands run inside the development
environment.

Tests that need a database start a private PostgreSQL cluster per test process from
the PostgreSQL 19 programs on `PATH`. The `dev` image installs the PGDG
`postgresql-19` 19.0 packages and `sqlx-cli` 0.9.0; on macOS, Homebrew's
`postgresql@19` provides the same programs.

## Dependency Policy

`deny.toml` allows Git dependencies only from the `VeoveoAI` organization; core itself
has none. JWT and audit signatures use AWS-LC. sqlx 0.9.1 connects to PostgreSQL over Rustls on
AWS-LC and trusts the platform's root certificates.

## Development Environment

```sh
docker build --target dev -t veoveo-core:dev .
docker run -d --name vv-core --cap-drop ALL veoveo-core:dev sleep infinity
```

The environment runs as its non-root user with every capability dropped, clones core
into `/home/sandbox/src` and holds no GitHub credential.

## License

Apache-2.0. See [LICENSE](LICENSE).
