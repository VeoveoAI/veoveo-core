# OAuth Client Assertions

## Standards And Protocols

| Standard | Profile |
| --- | --- |
| OAuth 2.0, RFC 6749 | Client credentials assertions; grant transport belongs to callers |
| RFC 7523 section 3.2 | JWT client authentication with equal client `iss` and `sub` |
| JWT RFC 7519 and JWS RFC 7515 through [`veoveo-jose`](../jose/DESIGN.md) | ML-DSA-87 only, the [cryptography profile](https://github.com/VeoveoAI/veoveo-docs/blob/main/ARCHITECTURE.md#cryptography); `kid` is the key's RFC 7638 thumbprint, a fresh UUIDv7 `jti`, Unix timestamps |
| RFC 9881 | The client's ML-DSA-87 private key as PKCS#8 PEM |

The library signs assertions without HTTP, database or authorization dependencies.
Owners admit credential files and token endpoints. Worker assertions take an admitted
OAuth client identity and a token endpoint that uses `https`, or `http` on a local
host as the [conventions](../../docs/CONVENTIONS.md#http-paths) allow. They expire after 60 seconds,
and generate a new assertion identifier on every call. Secret results expose text
only through an explicit method and clear their owned text on drop.

An explicit diagnostic signing method preserves the utility owner's chosen audience,
expiration and assertion identifier. It shares the same signing implementation.
It provides no endpoint transport policy or permission to dispatch a diagnostic assertion.
The utility confines its public fixture key to loopback endpoints; installed owners
provide their own private key. Public key identifiers use one admitted type.
