# OAuth Client Assertion Instructions

Follow root AGENTS.md and this component's DESIGN.md. Keep this library pure
client-assertion signing. HTTP discovery, file permissions, token caches, issuer
verification and domain authorization belong to callers. Keep ML-DSA-87 fixed and
never log private keys or assertions. Sign through `veoveo-jose`. Qualify claims,
signature, key selection, redaction and fresh jti with focused Rust controls;
installed authentication belongs to its owner.
