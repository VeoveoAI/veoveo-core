# Agent Instructions

These rules apply to veoveo-core.

- The design is in [docs/DATABASE.md](docs/DATABASE.md), [docs/CONVENTIONS.md](docs/CONVENTIONS.md)
  and each crate's `DESIGN.md` under `platform/` and `testing/`. Change the design in
  the same change as the code.
- Use upstream runtimes such as PostgreSQL unmodified. Adapt through
  supported configuration.
- Every name, identifier, format, wire field and protocol element follows a published
  standard or [`docs/CONVENTIONS.md`](docs/CONVENTIONS.md). A name that fits neither is a
  defect. Extend a standard only through its own extension mechanism.
- Prefer strong types: typed structs, enums and domain identifiers over raw strings and
  JSON wherever the shape is known.
- Keep test logic in Rust and tool behavior in each tool's own configuration. Do not add
  a task runner or shell scripts that hold test logic.
- `Cargo.toml` states the oldest compatible version of each dependency, such as
  `serde_json = "1.0.157"`, and the committed `Cargo.lock` holds the exact version every
  build uses, so a dependency moves only when its lockfile entry is updated. Libraries
  and programs alike state minimums, so a repository takes a dependency's fix by updating
  its own lockfile, whatever the libraries it uses require. Pin image digests. When raising a
  minimum or updating a lockfile entry, verify the latest stable release at its source.
- Core is protocol-independent and names no specific server or domain. MCP code belongs
  in `veoveo-hub-sdk`; server-owned actions, audit classes and details, targets,
  schemas and tests belong in the server's repository and reach the Hub through
  registration. Do not add a dependency on rmcp or on a `veoveo-mcp-*`,
  `veoveo-hub*` or `veoveo-service-*` crate.
- Fixtures shared with other repositories live in `testing/fixtures` and are exported by
  `veoveo-fixtures`. Core's own tests include the same files, so each fixture has
  one source.
- The database follows [`docs/DATABASE.md`](docs/DATABASE.md). Every static query is a
  `.sql` file run through sqlx's `query_file!` macros. After changing a query or a
  migration, regenerate `.sqlx` with `cargo sqlx prepare --workspace -- --all-targets
  --all-features` against a migrated database.
- Tests that need PostgreSQL use the store fixture, which runs a private `postgres` from
  the PostgreSQL 19 programs on `PATH`.
- Run `docker build --target check .` on Linux before pushing, and on macOS too when a
  change affects building or running there, such as the Dockerfile's development stage
  or platform-specific code. The `check`
  stage keeps Cargo's registry and the workspace `target/` in BuildKit cache mounts, so
  consecutive checks reuse compiled crates. These caches live only in the build host's
  BuildKit, are built by the operator from our own repositories, and are never used by
  factory builds, which share no writable cache.
- Commit small, coherent changes. Commits carry no AI or tool attribution.
