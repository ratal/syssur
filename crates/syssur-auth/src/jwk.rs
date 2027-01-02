//! JWK / JWKS parsing, OIDC discovery HTTP fetching, and `ring`-backed JWS verification.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::{hmac, signature};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

use crate::{AuthError, AuthHttpError, AuthRequestError};

const MAX_AUTH_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_AUTH_ERROR_BODY_BYTES: usize = 1_024;

/// Supported JWS signing algorithms (explicitly excludes `"none"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JwtAlgorithm {
    #[serde(rename = "HS256")]
    Hs256,
    #[serde(rename = "HS384")]
    Hs384,
    #[serde(rename = "HS512")]
    Hs512,
    #[serde(rename = "RS256")]
    Rs256,
    #[serde(rename = "RS384")]
    Rs384,
    #[serde(rename = "RS512")]
    Rs512,
    #[serde(rename = "PS256")]
    Ps256,
    #[serde(rename = "PS384")]
    Ps384,
    #[serde(rename = "PS512")]
    Ps512,
    #[serde(rename = "ES256")]
    Es256,
    #[serde(rename = "ES384")]
    Es384,
    #[serde(rename = "EdDSA")]
    EdDsa,
}

impl JwtAlgorithm {
    /// Parses a JOSE `alg` header string, rejecting `"none"` and unsupported algorithms.
    pub fn parse_alg(alg: &str) -> Result<Self, AuthError> {
        match alg {
            "HS256" => Ok(Self::Hs256),
            "HS384" => Ok(Self::Hs384),
            "HS512" => Ok(Self::Hs512),
            "RS256" => Ok(Self::Rs256),
            "RS384" => Ok(Self::Rs384),
            "RS512" => Ok(Self::Rs512),
            "PS256" => Ok(Self::Ps256),
            "PS384" => Ok(Self::Ps384),
            "PS512" => Ok(Self::Ps512),
            "ES256" => Ok(Self::Es256),
            "ES384" => Ok(Self::Es384),
            "EdDSA" => Ok(Self::EdDsa),
            other => Err(AuthError::UnsupportedAlgorithm(other.to_string())),
        }
    }

    /// Returns `true` for symmetric HMAC algorithms (`HS256`, `HS384`, `HS512`).
    pub fn is_symmetric(self) -> bool {
        matches!(self, Self::Hs256 | Self::Hs384 | Self::Hs512)
    }

    /// Returns the canonical JOSE algorithm name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hs256 => "HS256",
            Self::Hs384 => "HS384",
            Self::Hs512 => "HS512",
            Self::Rs256 => "RS256",
            Self::Rs384 => "RS384",
            Self::Rs512 => "RS512",
            Self::Ps256 => "PS256",
            Self::Ps384 => "PS384",
            Self::Ps512 => "PS512",
            Self::Es256 => "ES256",
            Self::Es384 => "ES384",
            Self::EdDsa => "EdDSA",
        }
    }

    /// All supported asymmetric OIDC/JWKS algorithms.
    pub fn all_asymmetric() -> Vec<Self> {
        vec![
            Self::Rs256,
            Self::Rs384,
            Self::Rs512,
            Self::Ps256,
            Self::Ps384,
            Self::Ps512,
            Self::Es256,
            Self::Es384,
            Self::EdDsa,
        ]
    }

    /// All supported symmetric HMAC algorithms.
    pub fn all_symmetric() -> Vec<Self> {
        vec![Self::Hs256, Self::Hs384, Self::Hs512]
    }
}

/// JSON Web Key (RFC 7517) supporting RSA, EC, OKP (Ed25519), and symmetric `oct` keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jwk {
    pub kty: String,
    #[serde(default)]
    pub kid: Option<String>,
    #[serde(default)]
    pub alg: Option<String>,
    #[serde(default, rename = "use")]
    pub r#use: Option<String>,
    #[serde(default)]
    pub n: Option<String>,
    #[serde(default)]
    pub e: Option<String>,
    #[serde(default)]
    pub crv: Option<String>,
    #[serde(default)]
    pub x: Option<String>,
    #[serde(default)]
    pub y: Option<String>,
    #[serde(default)]
    pub k: Option<String>,
}

/// JSON Web Key Set returned by an OIDC JWKS endpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwkSet {
    #[serde(default)]
    pub keys: Vec<Jwk>,
}

/// Subset of the OpenID Connect Provider Metadata document (RFC 8414 / OIDC Discovery 1.0).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcDiscoveryDocument {
    pub issuer: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub authorization_endpoint: Option<String>,
    #[serde(default)]
    pub token_endpoint: Option<String>,
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
}

/// Verifies an HMAC JWS signature against raw signing input bytes (`header_b64.payload_b64`).
pub fn verify_hmac(
    alg: JwtAlgorithm,
    secret_bytes: &[u8],
    signing_input: &[u8],
    sig: &[u8],
) -> Result<(), AuthError> {
    let hmac_alg = match alg {
        JwtAlgorithm::Hs256 => hmac::HMAC_SHA256,
        JwtAlgorithm::Hs384 => hmac::HMAC_SHA384,
        JwtAlgorithm::Hs512 => hmac::HMAC_SHA512,
        other => return Err(AuthError::UnsupportedAlgorithm(other.as_str().to_string())),
    };
    let key = hmac::Key::new(hmac_alg, secret_bytes);
    hmac::verify(&key, signing_input, sig).map_err(|_| AuthError::InvalidSignature)
}

/// Verifies a JWS signature using a [`Jwk`], enforcing key-type and algorithm consistency.
pub fn verify_with_jwk(
    alg: JwtAlgorithm,
    jwk: &Jwk,
    signing_input: &[u8],
    sig: &[u8],
) -> Result<(), AuthError> {
    if let Some(key_use) = jwk.r#use.as_deref() {
        if key_use != "sig" {
            return Err(AuthError::InvalidSignature);
        }
    }
    if let Some(key_alg) = jwk.alg.as_deref() {
        if key_alg != alg.as_str() {
            return Err(AuthError::InvalidSignature);
        }
    }

    match alg {
        JwtAlgorithm::Hs256 | JwtAlgorithm::Hs384 | JwtAlgorithm::Hs512 => {
            if jwk.kty != "oct" {
                return Err(AuthError::InvalidSignature);
            }
            let k_b64 = jwk.k.as_deref().ok_or(AuthError::InvalidSignature)?;
            let secret = decode_b64u(k_b64).map_err(|_| AuthError::InvalidSignature)?;
            verify_hmac(alg, &secret, signing_input, sig)
        }
        JwtAlgorithm::Rs256
        | JwtAlgorithm::Rs384
        | JwtAlgorithm::Rs512
        | JwtAlgorithm::Ps256
        | JwtAlgorithm::Ps384
        | JwtAlgorithm::Ps512 => {
            if jwk.kty != "RSA" {
                return Err(AuthError::InvalidSignature);
            }
            let n_b64 = jwk.n.as_deref().ok_or(AuthError::InvalidSignature)?;
            let e_b64 = jwk.e.as_deref().ok_or(AuthError::InvalidSignature)?;
            let n = decode_b64u(n_b64).map_err(|_| AuthError::InvalidSignature)?;
            let e = decode_b64u(e_b64).map_err(|_| AuthError::InvalidSignature)?;
            let rsa_alg: &'static signature::RsaParameters = match alg {
                JwtAlgorithm::Rs256 => &signature::RSA_PKCS1_2048_8192_SHA256,
                JwtAlgorithm::Rs384 => &signature::RSA_PKCS1_2048_8192_SHA384,
                JwtAlgorithm::Rs512 => &signature::RSA_PKCS1_2048_8192_SHA512,
                JwtAlgorithm::Ps256 => &signature::RSA_PSS_2048_8192_SHA256,
                JwtAlgorithm::Ps384 => &signature::RSA_PSS_2048_8192_SHA384,
                JwtAlgorithm::Ps512 => &signature::RSA_PSS_2048_8192_SHA512,
                _ => unreachable!(),
            };
            signature::RsaPublicKeyComponents { n, e }
                .verify(rsa_alg, signing_input, sig)
                .map_err(|_| AuthError::InvalidSignature)
        }
        JwtAlgorithm::Es256 | JwtAlgorithm::Es384 => {
            if jwk.kty != "EC" {
                return Err(AuthError::InvalidSignature);
            }
            let (expected_crv, coord_len, ec_alg): (
                &str,
                usize,
                &'static dyn signature::VerificationAlgorithm,
            ) = match alg {
                JwtAlgorithm::Es256 => ("P-256", 32, &signature::ECDSA_P256_SHA256_FIXED),
                JwtAlgorithm::Es384 => ("P-384", 48, &signature::ECDSA_P384_SHA384_FIXED),
                _ => unreachable!(),
            };
            if jwk.crv.as_deref() != Some(expected_crv) {
                return Err(AuthError::InvalidSignature);
            }
            let x_b64 = jwk.x.as_deref().ok_or(AuthError::InvalidSignature)?;
            let y_b64 = jwk.y.as_deref().ok_or(AuthError::InvalidSignature)?;
            let x = left_pad_coord(&decode_b64u(x_b64)?, coord_len)?;
            let y = left_pad_coord(&decode_b64u(y_b64)?, coord_len)?;
            let mut sec1 = Vec::with_capacity(1 + coord_len * 2);
            sec1.push(0x04);
            sec1.extend_from_slice(&x);
            sec1.extend_from_slice(&y);
            signature::UnparsedPublicKey::new(ec_alg, &sec1)
                .verify(signing_input, sig)
                .map_err(|_| AuthError::InvalidSignature)
        }
        JwtAlgorithm::EdDsa => {
            if jwk.kty != "OKP" || jwk.crv.as_deref() != Some("Ed25519") {
                return Err(AuthError::InvalidSignature);
            }
            let x_b64 = jwk.x.as_deref().ok_or(AuthError::InvalidSignature)?;
            let pub_bytes = decode_b64u(x_b64)?;
            signature::UnparsedPublicKey::new(&signature::ED25519, &pub_bytes)
                .verify(signing_input, sig)
                .map_err(|_| AuthError::InvalidSignature)
        }
    }
}

fn left_pad_coord(bytes: &[u8], expected_len: usize) -> Result<Vec<u8>, AuthError> {
    if bytes.len() > expected_len {
        return Err(AuthError::InvalidSignature);
    }
    let mut padded = vec![0u8; expected_len - bytes.len()];
    padded.extend_from_slice(bytes);
    Ok(padded)
}

/// Decodes unpadded base64url bytes.
pub(crate) fn decode_b64u(input: &str) -> Result<Vec<u8>, AuthError> {
    URL_SAFE_NO_PAD
        .decode(input.as_bytes())
        .map_err(|e| AuthError::MalformedToken(format!("invalid base64url segment: {e}")))
}

fn fetch_json_bytes_sync(url: &str, timeout: Duration) -> Result<Vec<u8>, AuthHttpError> {
    use std::io::Read;

    let request = ureq::get(url)
        .header("User-Agent", "syssur-auth")
        .header("Accept", "application/json")
        .config()
        .timeout_global(Some(timeout))
        .timeout_recv_body(Some(timeout))
        .http_status_as_error(false)
        .build();
    let mut response = request.call().map_err(|error| match error {
        ureq::Error::Timeout(_) => AuthHttpError::Timeout {
            seconds: timeout.as_secs().max(1),
        },
        other => AuthHttpError::Transport(other.to_string()),
    })?;
    let status = response.status().as_u16();
    let ok = response.status().is_success();
    let limit = if ok {
        MAX_AUTH_HTTP_BODY_BYTES
    } else {
        MAX_AUTH_ERROR_BODY_BYTES
    };
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| AuthHttpError::Transport(error.to_string()))?;
    if !ok {
        let body = bounded_error_body(&bytes);
        return Err(AuthHttpError::Status { status, body });
    }
    if bytes.len() > MAX_AUTH_HTTP_BODY_BYTES {
        return Err(AuthHttpError::BodyTooLarge {
            limit: MAX_AUTH_HTTP_BODY_BYTES,
        });
    }
    Ok(bytes)
}

fn bounded_error_body(bytes: &[u8]) -> String {
    let body = String::from_utf8_lossy(bytes);
    if body.len() <= MAX_AUTH_ERROR_BODY_BYTES {
        return body.trim().to_string();
    }
    let mut end = MAX_AUTH_ERROR_BODY_BYTES - '…'.len_utf8();
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", body[..end].trim_end())
}

async fn fetch_json_bytes(url: &str, timeout: Duration) -> Result<Vec<u8>, AuthHttpError> {
    let url = url.to_string();
    let worker_url = url.clone();
    let worker = tokio::task::spawn_blocking(move || fetch_json_bytes_sync(&worker_url, timeout));
    match worker.await {
        Ok(result) => result,
        Err(error) => Err(AuthHttpError::Worker(error.to_string())),
    }
}

/// Fetches an OpenID Connect Discovery document from `<issuer_url>/.well-known/openid-configuration`.
pub async fn fetch_oidc_discovery(issuer_url: &str) -> Result<OidcDiscoveryDocument, AuthError> {
    fetch_oidc_discovery_with_timeout(issuer_url, Duration::from_secs(10))
        .await
        .map_err(AuthError::from)
}

/// Fetches OIDC discovery with an explicit transport deadline.
pub async fn fetch_oidc_discovery_with_timeout(
    issuer_url: &str,
    timeout: Duration,
) -> Result<OidcDiscoveryDocument, AuthRequestError> {
    let base = issuer_url.trim_end_matches('/');
    let url = format!("{base}/.well-known/openid-configuration");
    let bytes = fetch_json_bytes(&url, timeout).await.map_err(|source| {
        AuthRequestError::DiscoveryHttp {
            url: url.clone(),
            source,
        }
    })?;
    serde_json::from_slice::<OidcDiscoveryDocument>(&bytes).map_err(|error| {
        AuthRequestError::InvalidDiscoveryJson {
            url,
            detail: error.to_string(),
        }
    })
}

/// Fetches a JSON Web Key Set from `jwks_uri`.
pub async fn fetch_jwks(jwks_uri: &str) -> Result<JwkSet, AuthError> {
    fetch_jwks_with_timeout(jwks_uri, Duration::from_secs(10))
        .await
        .map_err(AuthError::from)
}

/// Fetches a JWKS with an explicit transport deadline.
pub async fn fetch_jwks_with_timeout(
    jwks_uri: &str,
    timeout: Duration,
) -> Result<JwkSet, AuthRequestError> {
    let url = jwks_uri.to_string();
    let bytes =
        fetch_json_bytes(&url, timeout)
            .await
            .map_err(|source| AuthRequestError::JwksHttp {
                url: url.clone(),
                source,
            })?;
    serde_json::from_slice::<JwkSet>(&bytes).map_err(|error| AuthRequestError::InvalidJwksJson {
        url,
        detail: error.to_string(),
    })
}

/// Signs a compact JWT using an HMAC algorithm (`HS256`, `HS384`, or `HS512`).
pub fn sign_hs_jwt(
    alg: JwtAlgorithm,
    secret: &[u8],
    kid: Option<&str>,
    claims: &Value,
) -> Result<String, AuthError> {
    let hmac_alg = match alg {
        JwtAlgorithm::Hs256 => hmac::HMAC_SHA256,
        JwtAlgorithm::Hs384 => hmac::HMAC_SHA384,
        JwtAlgorithm::Hs512 => hmac::HMAC_SHA512,
        other => return Err(AuthError::UnsupportedAlgorithm(other.as_str().to_string())),
    };
    let header = serde_json::json!({
        "alg": alg.as_str(),
        "typ": "JWT",
        "kid": kid,
    });
    let header_bytes = serde_json::to_vec(&header)
        .map_err(|e| AuthError::MalformedToken(format!("serialize header: {e}")))?;
    let claims_bytes = serde_json::to_vec(claims)
        .map_err(|e| AuthError::MalformedToken(format!("serialize claims: {e}")))?;
    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header_bytes),
        URL_SAFE_NO_PAD.encode(claims_bytes)
    );
    let key = hmac::Key::new(hmac_alg, secret);
    let tag = hmac::sign(&key, signing_input.as_bytes());
    Ok(format!(
        "{signing_input}.{}",
        URL_SAFE_NO_PAD.encode(tag.as_ref())
    ))
}

#[cfg(test)]
mod tests {
    use super::bounded_error_body;

    #[test]
    fn error_body_truncation_preserves_utf8_and_byte_bound() {
        let raw = format!("{}é{}", "x".repeat(1_020), "z".repeat(20));
        let bounded = bounded_error_body(raw.as_bytes());
        assert!(bounded.ends_with('…'));
        assert!(bounded.len() <= 1_024);
    }
}
