# JOSE

`veoveo-jose` signs and verifies every Veoveo token: a compact JWS signed with ML-DSA-87,
the one signature algorithm of the architecture's
[cryptography profile](https://github.com/VeoveoAI/veoveo-docs/blob/main/ARCHITECTURE.md#cryptography). The Hub, the SDK, servers,
`veoveo-oauth` and the installer use it, and so do the Lore and OpenShell forks, which keep
jsonwebtoken only for outside identity providers that sign classically.

## Standards And Protocols

| Standard | Profile |
| --- | --- |
| [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final) through aws-lc-rs 1.18 | ML-DSA-87 key generation from a 32-byte seed, hedged signing with an empty context, and verification |
| [RFC 9964](https://www.rfc-editor.org/rfc/rfc9964) | JWS `alg` `ML-DSA-87`; JWK `kty` `AKP` with the raw 2,592-byte public key as `pub`; the seed as `priv` |
| RFC 7515 | Compact serialization only. The header holds `alg`, and optionally `kid` and `typ`; any other member, `crit` included, is refused |
| RFC 7638 | A key's `kid` is its thumbprint: base64url SHA-256 over `alg`, `kty` and `pub`, in that order |
| RFC 7519 section 4.1 | `iss`, `aud` as a string or an array, `exp`, `nbf` and `iat` as integers, with the claims a caller requires |
| [RFC 9881](https://www.rfc-editor.org/info/rfc9881) | PKCS#8 private keys in seed form, in DER or a `PRIVATE KEY` PEM block |

## Keys

A `SigningKey` is generated, read from PKCS#8 or expanded from its seed, and names itself
by its thumbprint. Debug output carries only that `kid`. A `VerifyingKey` admits exactly
2,592 bytes that parse as an ML-DSA-87 public key.

## Tokens

`SigningKey::sign` writes the header with the key's `kid` and the caller's `typ`, the
claims as JSON, and the signature. `Jws::parse` splits a token into three base64url parts
without padding, reads the header and admits only a 4,627-byte signature. Only the header
may be read before `Jws::verify`, and only to choose the key; `verify` refuses a key the
header does not name. Because a key's `kid` is its thumbprint, an outside issuer's
ML-DSA-87 key verifies only when the issuer also names it by its thumbprint.
`verify_claims` admits a JSON object.

`Validation` checks the required claims, `iss`, `aud` and the types of `exp`, `nbf` and
`iat`. Given the time, it checks `exp` and `nbf` whenever present, with no leeway: a token
is valid from `nbf` until before `exp`. A caller with its own clock-skew rule, such as a
registration statement's, passes no time and checks time itself. Profile claims
such as `typ` and `jti` are the caller's to check.

The test vector is the ML-DSA-87 example of RFC 9964 Appendix A.1: the all-zero seed
derives its public key and `kid`, and its JWS verifies.

## Choice Of Implementation

jsonwebtoken, which verifies tokens from outside identity providers, has no ML-DSA and
refuses a token whose header names `ML-DSA-87`. Of the crates that implement RFC 9964,
[jwt-simple](https://crates.io/crates/jwt-simple) is the established one. It was declined:
it signs ML-DSA with BoringSSL, or with a pure-Rust backend, and links the classical
algorithms the profile excludes. This crate instead builds on aws-lc-rs, which every Veoveo
binary already links for TLS. One cryptographic library then serves both TLS and
signatures, and no excluded algorithm is linked. The cost is owning the format code, which
the RFC 9964 test vector and this crate's tests hold. Crates on RustCrypto's pre-1.0
`ml-dsa` were declined for the same reason.
