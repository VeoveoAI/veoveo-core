//! OAuth client assertions signed with ML-DSA-87, the profile's one signature algorithm.
//! Transport and credential files belong to callers.
use serde::Serialize;
use std::time::{SystemTime, UNIX_EPOCH};
use veoveo_types::{IdMetadata, IdProfile, IdProfileSpec, IdentifierError, OAuthClientId};
use zeroize::Zeroizing;

pub const CLIENT_ASSERTION_TYPE: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
pub const ASSERTION_LIFETIME_SECONDS: u64 = 60;

/// Public key selector, admitted once for JWT headers and configuration.
#[veoveo_types::id(text(KeyIds))]
pub struct ClientAssertionKeyId(String);
#[doc(hidden)]
pub struct KeyIds;
impl IdProfile for KeyIds {
    type Error = IdentifierError;
    const PROFILE: IdProfileSpec<Self::Error> = IdProfileSpec::text(|value, _: IdMetadata| {
        if value.is_empty()
            || value.len() > 128
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        {
            return Err(IdentifierError::new(
                value,
                "key id requires 1..128 ASCII letters, digits, hyphens, underscores or dots",
            ));
        }
        Ok(())
    });
}
#[derive(Debug, thiserror::Error)]
pub enum AssertionError {
    #[error("invalid ML-DSA-87 client signing key")]
    InvalidKey,
    #[error("invalid client assertion time")]
    InvalidTime,
    #[error("client assertion requires an HTTPS token endpoint without credentials or fragment")]
    InvalidEndpoint,
    #[error("client assertion signing failed")]
    Signing,
}

pub struct ClientAssertion(Zeroizing<String>);
impl ClientAssertion {
    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for ClientAssertion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ClientAssertion([REDACTED])")
    }
}
/// Signs a client's assertions with its ML-DSA-87 key. Each assertion names the key by
/// its RFC 7638 thumbprint.
pub struct ClientAssertionSigner {
    key_id: ClientAssertionKeyId,
    key: veoveo_jose::SigningKey,
}
#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a OAuthClientId,
    sub: &'a OAuthClientId,
    aud: &'a str,
    iat: u64,
    nbf: u64,
    exp: u64,
    jti: &'a str,
}
impl ClientAssertionSigner {
    /// Admit an ML-DSA-87 PKCS#8 private key in PEM.
    pub fn from_pkcs8_pem(pem: &[u8]) -> Result<Self, AssertionError> {
        veoveo_jose::SigningKey::from_pkcs8_pem(pem)
            .map_err(|_| AssertionError::InvalidKey)
            .and_then(Self::from_key)
    }
    /// The owner supplies its already admitted key.
    pub fn from_key(key: veoveo_jose::SigningKey) -> Result<Self, AssertionError> {
        let key_id =
            ClientAssertionKeyId::parse(key.key_id()).map_err(|_| AssertionError::InvalidKey)?;
        Ok(Self { key_id, key })
    }
    /// The `kid` of every assertion: the key's RFC 7638 thumbprint.
    pub fn key_id(&self) -> &ClientAssertionKeyId {
        &self.key_id
    }
    /// The raw ML-DSA-87 public key, for the client's registered JWK.
    pub fn public_key(&self) -> &[u8] {
        self.key.public_key()
    }
    /// Worker assertions bind the exact canonical token endpoint and expire after 60
    /// seconds. The endpoint uses https, or http on a local host.
    pub fn assertion(
        &self,
        client: &OAuthClientId,
        endpoint: &url::Url,
    ) -> Result<ClientAssertion, AssertionError> {
        let transport = match endpoint.scheme() {
            "https" => true,
            "http" => veoveo_types::is_local_host(endpoint),
            _ => false,
        };
        if !transport
            || endpoint.host_str().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.fragment().is_some()
        {
            return Err(AssertionError::InvalidEndpoint);
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| AssertionError::InvalidTime)?
            .as_secs();
        self.diagnostic_assertion(
            client,
            endpoint.as_str(),
            now,
            now.checked_add(ASSERTION_LIFETIME_SECONDS)
                .ok_or(AssertionError::InvalidTime)?,
            &uuid::Uuid::now_v7().to_string(),
        )
    }
    /// Explicit diagnostic claims preserve owner negative probes; callers own their transport admission.
    pub fn diagnostic_assertion(
        &self,
        client: &OAuthClientId,
        audience: &str,
        issued_at: u64,
        expires_at: u64,
        jwt_id: &str,
    ) -> Result<ClientAssertion, AssertionError> {
        let claims = Claims {
            iss: client,
            sub: client,
            aud: audience,
            iat: issued_at,
            nbf: issued_at,
            exp: expires_at,
            jti: jwt_id,
        };
        self.key
            .sign(None, &claims)
            .map(|token| ClientAssertion(Zeroizing::new(token)))
            .map_err(|_| AssertionError::Signing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signer() -> ClientAssertionSigner {
        let (_, pkcs8) = veoveo_jose::SigningKey::generate().unwrap();
        ClientAssertionSigner::from_pkcs8_pem(veoveo_jose::pkcs8_pem(&pkcs8).as_bytes()).unwrap()
    }

    fn claims(signer: &ClientAssertionSigner, assertion: &ClientAssertion) -> serde_json::Value {
        let jws = veoveo_jose::Jws::parse(assertion.expose_secret()).unwrap();
        assert_eq!(jws.header().kid.as_deref(), Some(signer.key_id().as_str()));
        let key = veoveo_jose::VerifyingKey::new(signer.public_key()).unwrap();
        serde_json::Value::Object(jws.verify_claims(&key).unwrap())
    }

    #[test]
    fn worker_assertions_bind_client_endpoint_key_and_fresh_short_identity() {
        let signer = signer();
        assert_eq!(
            signer.key_id().as_str(),
            veoveo_jose::thumbprint(signer.public_key())
        );
        let client = OAuthClientId::parse("worker").unwrap();
        let endpoint = url::Url::parse("https://issuer.fixture/oauth/token").unwrap();
        let first = signer.assertion(&client, &endpoint).unwrap();
        let second = signer.assertion(&client, &endpoint).unwrap();
        assert_eq!(format!("{first:?}"), "ClientAssertion([REDACTED])");
        let first = claims(&signer, &first);
        let second = claims(&signer, &second);
        assert_eq!(first["iss"], client.as_str());
        assert_eq!(first["sub"], client.as_str());
        assert_eq!(first["aud"], endpoint.as_str());
        assert_eq!(first["nbf"], first["iat"]);
        assert_eq!(
            first["exp"].as_u64().unwrap() - first["iat"].as_u64().unwrap(),
            60
        );
        assert_ne!(first["jti"], second["jti"]);
        uuid::Uuid::parse_str(first["jti"].as_str().unwrap()).unwrap();
        let local = url::Url::parse("http://127.0.0.1:8080/oauth/token").unwrap();
        signer.assertion(&client, &local).unwrap();
        for endpoint in [
            "http://issuer.fixture/token",
            "ftp://127.0.0.1/token",
            "https://user@issuer.fixture/token",
            "https://issuer.fixture/token#fragment",
        ] {
            assert!(matches!(
                signer.assertion(&client, &url::Url::parse(endpoint).unwrap()),
                Err(AssertionError::InvalidEndpoint)
            ));
        }
        let diagnostic = signer
            .diagnostic_assertion(
                &client,
                "chosen-negative-audience",
                10,
                20,
                "chosen-replay-id",
            )
            .unwrap();
        let claims = claims(&signer, &diagnostic);
        assert_eq!(claims["aud"], "chosen-negative-audience");
        assert_eq!(claims["jti"], "chosen-replay-id");
        assert_eq!(claims["exp"], 20);
    }

    #[test]
    fn key_admission_and_errors_preserve_redaction() {
        for key_id in ["", "bad key", "bad/key"] {
            assert!(ClientAssertionKeyId::parse(key_id).is_err());
        }
        let error = ClientAssertionSigner::from_pkcs8_pem(b"private malformed key")
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "invalid ML-DSA-87 client signing key");
    }
}
