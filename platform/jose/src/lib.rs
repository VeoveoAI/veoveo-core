//! Compact JWS (RFC 7515) signed with ML-DSA-87 (FIPS 204, RFC 9964), the one signature
//! algorithm of the architecture's cryptography profile, with RFC 7638 key thumbprints
//! and the RFC 7519 registered-claim checks a verifier needs.
use std::fmt;

use aws_lc_rs::signature::{
    KeyPair as _, ML_DSA_87, ML_DSA_87_SIGNING, ParsedPublicKey, PqdsaKeyPair,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// The JWS `alg` and JWK `alg` of every signature (RFC 9964).
pub const ALGORITHM: &str = "ML-DSA-87";
/// The JWK `kty` of an ML-DSA key (RFC 9964 section 3).
pub const KEY_TYPE: &str = "AKP";
/// The raw ML-DSA-87 public key, the JWK `pub`.
pub const PUBLIC_KEY_LEN: usize = 2592;
/// An ML-DSA-87 signature.
pub const SIGNATURE_LEN: usize = 4627;
/// The ML-DSA seed, the JWK `priv` (RFC 9964 section 4).
pub const SEED_LEN: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum JoseError {
    #[error("not an ML-DSA-87 key")]
    InvalidKey,
    #[error("not a compact JWS")]
    Malformed,
    #[error("the JWS header is not `alg` ML-DSA-87 with at most `kid` and `typ`")]
    UnsupportedHeader,
    #[error("the JWS names another key")]
    KeyMismatch,
    #[error("the JWS signature does not verify")]
    Signature,
    #[error("signing failed")]
    Signing,
    #[error("the JWS payload is not a JSON object")]
    Claims,
    #[error("claim `{0}` is missing or does not match")]
    Claim(&'static str),
    #[error("the token has expired")]
    Expired,
    #[error("the token is not yet valid")]
    NotYetValid,
}

/// The RFC 7638 thumbprint of an ML-DSA-87 public key: base64url SHA-256 over `alg`,
/// `kty` and `pub`, in that order (RFC 9964 section 6). RFC 7638 fixes SHA-256.
pub fn thumbprint(public_key: &[u8]) -> String {
    let canonical = format!(
        r#"{{"alg":"{ALGORITHM}","kty":"{KEY_TYPE}","pub":"{}"}}"#,
        URL_SAFE_NO_PAD.encode(public_key)
    );
    URL_SAFE_NO_PAD.encode(Sha256::digest(canonical.as_bytes()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Algorithm {
    #[serde(rename = "ML-DSA-87")]
    MlDsa87,
}

/// The JOSE header of every token: `alg` is ML-DSA-87, `kid` names the key by its
/// thumbprint and `typ` is the token's media type when its profile has one. Any other
/// member, `crit` included, is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    alg: Algorithm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typ: Option<String>,
}

/// An ML-DSA-87 signing key. Debug never includes key material.
pub struct SigningKey {
    pair: PqdsaKeyPair,
    key_id: String,
}

impl SigningKey {
    /// A new key and its PKCS#8 document, which holds the seed (RFC 9881).
    pub fn generate() -> Result<(Self, Zeroizing<Vec<u8>>), JoseError> {
        let pair = PqdsaKeyPair::generate(&ML_DSA_87_SIGNING).map_err(|_| JoseError::Signing)?;
        let pkcs8 = Zeroizing::new(
            pair.to_pkcs8v1()
                .map_err(|_| JoseError::InvalidKey)?
                .as_ref()
                .to_vec(),
        );
        Ok((Self::from_pair(pair), pkcs8))
    }

    /// Admit an ML-DSA-87 PKCS#8 private key.
    pub fn from_pkcs8(der: &[u8]) -> Result<Self, JoseError> {
        PqdsaKeyPair::from_pkcs8(&ML_DSA_87_SIGNING, der)
            .map(Self::from_pair)
            .map_err(|_| JoseError::InvalidKey)
    }

    /// Admit an ML-DSA-87 PKCS#8 private key in PEM (`PRIVATE KEY`).
    pub fn from_pkcs8_pem(pem: &[u8]) -> Result<Self, JoseError> {
        Self::from_pkcs8(&pem_private_key(pem)?)
    }

    /// Expand a 32-byte seed, the JWK `priv` of RFC 9964.
    pub fn from_seed(seed: &[u8; SEED_LEN]) -> Result<Self, JoseError> {
        PqdsaKeyPair::from_seed(&ML_DSA_87_SIGNING, seed)
            .map(Self::from_pair)
            .map_err(|_| JoseError::InvalidKey)
    }

    fn from_pair(pair: PqdsaKeyPair) -> Self {
        let key_id = thumbprint(pair.public_key().as_ref());
        Self { pair, key_id }
    }

    /// The raw 2,592-byte public key.
    pub fn public_key(&self) -> &[u8] {
        self.pair.public_key().as_ref()
    }

    /// The key's RFC 7638 thumbprint, the `kid` of every JWS it signs.
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    /// The key as a verifier.
    pub fn verifying_key(&self) -> VerifyingKey {
        VerifyingKey::new(self.public_key()).expect("a key pair's public key parses")
    }

    /// Sign `claims` as a compact JWS whose header names this key and `typ`.
    pub fn sign(&self, typ: Option<&str>, claims: &impl Serialize) -> Result<String, JoseError> {
        let header = Header {
            alg: Algorithm::MlDsa87,
            kid: Some(self.key_id.clone()),
            typ: typ.map(str::to_owned),
        };
        let mut token = encode_part(&header)?;
        token.push('.');
        token.push_str(&encode_part(claims)?);
        let mut signature = vec![0; SIGNATURE_LEN];
        self.pair
            .sign(token.as_bytes(), &mut signature)
            .map_err(|_| JoseError::Signing)?;
        token.push('.');
        token.push_str(&URL_SAFE_NO_PAD.encode(signature));
        Ok(token)
    }
}

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SigningKey")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

fn encode_part(value: &impl Serialize) -> Result<String, JoseError> {
    serde_json::to_vec(value)
        .map(|json| URL_SAFE_NO_PAD.encode(json))
        .map_err(|_| JoseError::Signing)
}

/// The DER inside a `PRIVATE KEY` PEM block.
fn pem_private_key(pem: &[u8]) -> Result<Zeroizing<Vec<u8>>, JoseError> {
    let text = std::str::from_utf8(pem).map_err(|_| JoseError::InvalidKey)?;
    let body = text
        .trim()
        .strip_prefix("-----BEGIN PRIVATE KEY-----")
        .and_then(|rest| rest.strip_suffix("-----END PRIVATE KEY-----"))
        .ok_or(JoseError::InvalidKey)?;
    let base64 = Zeroizing::new(
        body.chars()
            .filter(|character| !character.is_ascii_whitespace())
            .collect::<String>(),
    );
    STANDARD
        .decode(base64.as_bytes())
        .map(Zeroizing::new)
        .map_err(|_| JoseError::InvalidKey)
}

/// A PKCS#8 document as a `PRIVATE KEY` PEM block, 64 characters a line.
pub fn pkcs8_pem(der: &[u8]) -> Zeroizing<String> {
    let body = Zeroizing::new(STANDARD.encode(der));
    let mut pem = Zeroizing::new(String::from("-----BEGIN PRIVATE KEY-----\n"));
    for line in body.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(line).expect("base64 is ASCII"));
        pem.push('\n');
    }
    pem.push_str("-----END PRIVATE KEY-----\n");
    pem
}

/// An ML-DSA-87 verification key, named by its thumbprint.
#[derive(Clone)]
pub struct VerifyingKey {
    key: ParsedPublicKey,
    key_id: String,
}

impl VerifyingKey {
    /// Admit a raw 2,592-byte ML-DSA-87 public key.
    pub fn new(public_key: &[u8]) -> Result<Self, JoseError> {
        if public_key.len() != PUBLIC_KEY_LEN {
            return Err(JoseError::InvalidKey);
        }
        let key =
            ParsedPublicKey::new(&ML_DSA_87, public_key).map_err(|_| JoseError::InvalidKey)?;
        Ok(Self {
            key,
            key_id: thumbprint(public_key),
        })
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }
}

impl fmt::Debug for VerifyingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerifyingKey")
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

/// A compact JWS whose header has been read and whose signature has not been checked.
pub struct Jws<'a> {
    header: Header,
    signing_input: &'a str,
    payload: &'a str,
    signature: Vec<u8>,
}

impl<'a> Jws<'a> {
    /// Split a compact JWS and read its header. Only the header may be used before
    /// [`Jws::verify`], and only to choose the key.
    pub fn parse(token: &'a str) -> Result<Self, JoseError> {
        let (signing_input, signature) = token.rsplit_once('.').ok_or(JoseError::Malformed)?;
        let (header, payload) = signing_input.split_once('.').ok_or(JoseError::Malformed)?;
        if header.is_empty() || payload.contains('.') {
            return Err(JoseError::Malformed);
        }
        let header = URL_SAFE_NO_PAD
            .decode(header)
            .map_err(|_| JoseError::Malformed)?;
        let header = serde_json::from_slice(&header).map_err(|_| JoseError::UnsupportedHeader)?;
        let signature = URL_SAFE_NO_PAD
            .decode(signature)
            .map_err(|_| JoseError::Malformed)?;
        if signature.len() != SIGNATURE_LEN {
            return Err(JoseError::Signature);
        }
        Ok(Self {
            header,
            signing_input,
            payload,
            signature,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// Check the signature with `key` and return the payload. A header that names a key
    /// names `key`.
    pub fn verify(&self, key: &VerifyingKey) -> Result<Vec<u8>, JoseError> {
        if self
            .header
            .kid
            .as_deref()
            .is_some_and(|kid| kid != key.key_id)
        {
            return Err(JoseError::KeyMismatch);
        }
        key.key
            .verify_sig(self.signing_input.as_bytes(), &self.signature)
            .map_err(|_| JoseError::Signature)?;
        URL_SAFE_NO_PAD
            .decode(self.payload)
            .map_err(|_| JoseError::Malformed)
    }

    /// Check the signature with `key` and return the payload as a JWT claims set.
    pub fn verify_claims(&self, key: &VerifyingKey) -> Result<Map<String, Value>, JoseError> {
        match serde_json::from_slice(&self.verify(key)?) {
            Ok(Value::Object(claims)) => Ok(claims),
            _ => Err(JoseError::Claims),
        }
    }
}

/// The registered claims (RFC 7519 section 4.1) a verifier checks. With a time, `exp`
/// and `nbf` are checked whenever present, with no leeway: a token is valid from `nbf`
/// until before `exp`. Without one, the caller checks time by its own rule.
#[derive(Debug, Clone, Copy)]
pub struct Validation<'a> {
    /// The required `iss`.
    pub issuer: Option<&'a str>,
    /// An audience `aud` must name, as a string or one member of an array.
    pub audience: Option<&'a str>,
    /// Claims that must be present.
    pub required: &'a [&'static str],
    /// The time of the check in seconds since the epoch.
    pub now: Option<i64>,
}

impl Validation<'_> {
    pub fn check(&self, claims: &Map<String, Value>) -> Result<(), JoseError> {
        if let Some(missing) = self
            .required
            .iter()
            .find(|name| !claims.contains_key(**name))
        {
            return Err(JoseError::Claim(missing));
        }
        if let Some(issuer) = self.issuer
            && claims.get("iss").and_then(Value::as_str) != Some(issuer)
        {
            return Err(JoseError::Claim("iss"));
        }
        if let Some(audience) = self.audience {
            let named = match claims.get("aud") {
                Some(Value::String(aud)) => aud == audience,
                Some(Value::Array(auds)) => auds.iter().any(|aud| aud.as_str() == Some(audience)),
                _ => false,
            };
            if !named {
                return Err(JoseError::Claim("aud"));
            }
        }
        let time = |name: &'static str| {
            claims
                .get(name)
                .map(|value| value.as_i64().ok_or(JoseError::Claim(name)))
                .transpose()
        };
        let (exp, nbf) = (time("exp")?, time("nbf")?);
        time("iat")?;
        if let Some(now) = self.now {
            if exp.is_some_and(|exp| now >= exp) {
                return Err(JoseError::Expired);
            }
            if nbf.is_some_and(|nbf| now < nbf) {
                return Err(JoseError::NotYetValid);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// RFC 9964 Appendix A.1: the ML-DSA-87 key from the all-zero seed and its JWS.
    fn vector() -> Value {
        serde_json::from_str(include_str!("../testdata/rfc9964-ml-dsa-87.json")).unwrap()
    }

    #[test]
    fn rfc9964_seed_key_thumbprint_and_signature() {
        let vector = vector();
        let public = URL_SAFE_NO_PAD
            .decode(vector["jwk"]["pub"].as_str().unwrap())
            .unwrap();
        let key = SigningKey::from_seed(&[0; SEED_LEN]).unwrap();
        assert_eq!(key.public_key(), public.as_slice());
        assert_eq!(key.key_id(), vector["jwk"]["kid"].as_str().unwrap());
        let jws = Jws::parse(vector["jws"].as_str().unwrap()).unwrap();
        assert_eq!(jws.header().kid.as_deref(), Some(key.key_id()));
        assert_eq!(
            jws.verify(&VerifyingKey::new(&public).unwrap()).unwrap(),
            vector["payload"].as_str().unwrap().as_bytes()
        );
    }

    #[test]
    fn tokens_round_trip_and_refuse_tampering_other_keys_and_other_algorithms() {
        let (key, pkcs8) = SigningKey::generate().unwrap();
        let reread = SigningKey::from_pkcs8_pem(pkcs8_pem(&pkcs8).as_bytes()).unwrap();
        assert_eq!(reread.public_key(), key.public_key());
        let token = key
            .sign(
                Some("at+jwt"),
                &json!({"iss": "https://hub.test", "sub": "a"}),
            )
            .unwrap();
        let jws = Jws::parse(&token).unwrap();
        assert_eq!(jws.header().typ.as_deref(), Some("at+jwt"));
        assert_eq!(jws.verify_claims(&key.verifying_key()).unwrap()["sub"], "a");

        let (other, _) = SigningKey::generate().unwrap();
        assert_eq!(
            jws.verify(&other.verifying_key()).unwrap_err(),
            JoseError::KeyMismatch
        );
        let (head, rest) = token.split_once('.').unwrap();
        let (_, signature) = rest.split_once('.').unwrap();
        let forged_claims = URL_SAFE_NO_PAD.encode(br#"{"iss":"https://hub.test","sub":"b"}"#);
        let forged = format!("{head}.{forged_claims}.{signature}");
        assert_eq!(
            Jws::parse(&forged)
                .unwrap()
                .verify(&key.verifying_key())
                .unwrap_err(),
            JoseError::Signature
        );
        for header in [
            json!({"alg": "EdDSA", "kid": key.key_id()}),
            json!({"alg": "ES256"}),
            json!({"alg": "none"}),
            json!({"alg": ALGORITHM, "crit": ["b64"], "b64": false}),
        ] {
            let header = URL_SAFE_NO_PAD.encode(header.to_string());
            assert_eq!(
                Jws::parse(&format!("{header}.{forged_claims}.{signature}"))
                    .err()
                    .unwrap(),
                JoseError::UnsupportedHeader
            );
        }
        assert_eq!(
            Jws::parse(&format!("{head}.{forged_claims}"))
                .err()
                .unwrap(),
            JoseError::Malformed
        );
        assert!(VerifyingKey::new(&[0; 32]).is_err());
        assert!(SigningKey::from_pkcs8(&[0; 48]).is_err());
    }

    #[test]
    fn registered_claims_bound_issuer_audience_and_time() {
        let claims = |value: Value| value.as_object().unwrap().clone();
        let validation = Validation {
            issuer: Some("https://hub.test"),
            audience: Some("https://server.test/mcp"),
            required: &["exp", "iat", "iss", "aud", "sub", "nbf"],
            now: Some(100),
        };
        let valid = json!({"iss": "https://hub.test", "aud": "https://server.test/mcp",
            "sub": "a", "iat": 90, "nbf": 90, "exp": 160});
        validation.check(&claims(valid.clone())).unwrap();
        let mut array = valid.clone();
        array["aud"] = json!(["https://other.test", "https://server.test/mcp"]);
        validation.check(&claims(array)).unwrap();
        for (change, error) in [
            (
                json!({"iss": "https://other.test"}),
                JoseError::Claim("iss"),
            ),
            (
                json!({"aud": "https://other.test"}),
                JoseError::Claim("aud"),
            ),
            (json!({"exp": 100}), JoseError::Expired),
            (json!({"nbf": 101}), JoseError::NotYetValid),
            (json!({"exp": "160"}), JoseError::Claim("exp")),
        ] {
            let mut claims_set = valid.clone();
            for (name, value) in change.as_object().unwrap() {
                claims_set[name] = value.clone();
            }
            assert_eq!(validation.check(&claims(claims_set)).unwrap_err(), error);
        }
        let untimed = Validation {
            now: None,
            ..validation
        };
        let mut late = valid.clone();
        late["exp"] = json!(50);
        untimed.check(&claims(late)).unwrap();
        let mut missing = valid;
        missing.as_object_mut().unwrap().remove("sub");
        assert_eq!(
            validation.check(&claims(missing)).unwrap_err(),
            JoseError::Claim("sub")
        );
    }
}
