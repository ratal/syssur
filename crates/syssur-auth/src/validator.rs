//! OIDC/JWT validation engine, configuration loader, and JWKS cache with rotation refresh.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use tokio::sync::{Mutex, RwLock};

use crate::claims::{JwtHeader, RawJwtClaims, UserIdentity};
use crate::jwk::{decode_b64u, verify_hmac, verify_with_jwk, JwkSet, JwtAlgorithm};

/// Errors produced during authentication configuration loading, JWKS discovery, or token validation.
#[derive(Clone, Debug, Error)]
pub enum AuthError {
    #[error("missing bearer token")]
    MissingToken,
    #[error("malformed JWT: {0}")]
    MalformedToken(String),
    #[error("unsupported or disallowed JWT algorithm: {0}")]
    UnsupportedAlgorithm(String),
    #[error("invalid token signature")]
    InvalidSignature,
    #[error("no matching verification key found: {0}")]
    KeyNotFound(String),
    #[error("token expired at {exp} (now={now})")]
    TokenExpired { exp: i64, now: i64 },
    #[error("token not valid before {nbf} (now={now})")]
    TokenNotYetValid { nbf: i64, now: i64 },
    #[error("invalid issuer: expected '{expected}', got {actual:?}")]
    InvalidIssuer {
        expected: String,
        actual: Option<String>,
    },
    #[error("invalid audience: expected '{expected}'")]
    InvalidAudience { expected: String },
    #[error("JWT is missing non-empty 'sub' claim")]
    MissingSubject,
    #[error("OIDC discovery failed: {0}")]
    DiscoveryError(String),
    #[error("JWKS fetch failed: {0}")]
    JwksFetchError(String),
    #[error("invalid auth configuration: {0}")]
    InvalidConfig(String),
}

/// Classified failure while performing an OIDC/JWKS HTTP operation.
#[derive(Clone, Debug, Error)]
pub enum AuthHttpError {
    /// The HTTP client failed before a response completed.
    #[error("HTTP request failed: {0}")]
    Transport(String),
    /// The endpoint returned a non-success HTTP status.
    #[error("HTTP {status}: {body}")]
    Status {
        /// Response status code.
        status: u16,
        /// Bounded response text, for operator diagnostics.
        body: String,
    },
    /// The blocking request exceeded its configured deadline.
    #[error("request timed out after {seconds} seconds")]
    Timeout {
        /// Configured deadline in seconds.
        seconds: u64,
    },
    /// The endpoint response exceeded the authentication-response byte cap.
    #[error("HTTP response exceeded {limit} bytes")]
    BodyTooLarge {
        /// Maximum accepted response size.
        limit: usize,
    },
    /// The blocking task could not be joined.
    #[error("blocking HTTP worker failed: {0}")]
    Worker(String),
}

/// Classified OIDC discovery or JWKS response failure from a typed HTTP fetch.
#[derive(Clone, Debug, Error)]
pub enum AuthRequestError {
    /// OIDC discovery transport or status failed.
    #[error("OIDC discovery failed for {url}: {source}")]
    DiscoveryHttp {
        /// Discovery endpoint URL.
        url: String,
        /// Typed transport/status failure.
        #[source]
        source: AuthHttpError,
    },
    /// OIDC discovery returned malformed JSON.
    #[error("OIDC discovery returned invalid JSON from {url}: {detail}")]
    InvalidDiscoveryJson {
        /// Discovery endpoint URL.
        url: String,
        /// Decoder diagnostic.
        detail: String,
    },
    /// JWKS transport or status failed.
    #[error("JWKS fetch failed for {url}: {source}")]
    JwksHttp {
        /// JWKS endpoint URL.
        url: String,
        /// Typed transport/status failure.
        #[source]
        source: AuthHttpError,
    },
    /// JWKS returned malformed JSON.
    #[error("JWKS endpoint {url} returned invalid JSON: {detail}")]
    InvalidJwksJson {
        /// JWKS endpoint URL.
        url: String,
        /// Decoder diagnostic.
        detail: String,
    },
}

impl From<AuthRequestError> for AuthError {
    fn from(error: AuthRequestError) -> Self {
        match error {
            AuthRequestError::DiscoveryHttp { url, source } => {
                Self::DiscoveryError(format!("{url}: {source}"))
            }
            AuthRequestError::InvalidDiscoveryJson { url, detail } => {
                Self::DiscoveryError(format!("invalid discovery JSON from {url}: {detail}"))
            }
            AuthRequestError::JwksHttp { url, source } => {
                Self::JwksFetchError(format!("{url}: {source}"))
            }
            AuthRequestError::InvalidJwksJson { url, detail } => {
                Self::JwksFetchError(format!("invalid JWKS JSON from {url}: {detail}"))
            }
        }
    }
}

/// Server authentication enforcement mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AuthMode {
    /// No token required; requests resolve to [`UserIdentity::anonymous()`].
    #[default]
    Disabled,
    /// Anonymous allowed when no token is provided; presented tokens are strictly validated.
    Optional,
    /// Every protected endpoint requires a valid token.
    Required,
}

impl AuthMode {
    /// Parses a mode name (`"disabled"`, `"optional"`, `"required"`).
    pub fn parse(raw: &str) -> Result<Self, AuthError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "disabled" | "off" | "none" => Ok(Self::Disabled),
            "optional" | "permissive" => Ok(Self::Optional),
            "required" | "strict" | "oidc" | "jwt" => Ok(Self::Required),
            other => Err(AuthError::InvalidConfig(format!(
                "unsupported SYSSUR_AUTH_MODE '{other}' (expected disabled, optional, or required)"
            ))),
        }
    }

    /// Canonical lowercase representation of the mode.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Optional => "optional",
            Self::Required => "required",
        }
    }
}

/// Configuration for [`TokenValidator`].
#[derive(Clone, Debug)]
pub struct AuthConfig {
    pub mode: AuthMode,
    pub issuer: Option<String>,
    pub audience: Option<String>,
    pub jwks_uri: Option<String>,
    pub static_jwks: Option<JwkSet>,
    pub hs_secret: Option<Vec<u8>>,
    pub allowed_algorithms: Vec<JwtAlgorithm>,
    pub clock_skew_secs: u64,
    pub jwks_cache_ttl_secs: u64,
    pub require_exp: bool,
    pub roles_claim: Option<String>,
    pub groups_claim: Option<String>,
}

impl Default for AuthConfig {
    fn default() -> Self {
        let mut allowed_algorithms = JwtAlgorithm::all_asymmetric();
        allowed_algorithms.extend(JwtAlgorithm::all_symmetric());
        Self {
            mode: AuthMode::Disabled,
            issuer: None,
            audience: None,
            jwks_uri: None,
            static_jwks: None,
            hs_secret: None,
            allowed_algorithms,
            clock_skew_secs: 60,
            jwks_cache_ttl_secs: 300,
            require_exp: true,
            roles_claim: None,
            groups_claim: None,
        }
    }
}

impl AuthConfig {
    /// Loads [`AuthConfig`] from `SYSSUR_*` environment variables.
    pub fn from_env() -> Result<Self, AuthError> {
        let issuer = env_non_empty("SYSSUR_OIDC_ISSUER");
        let audience = env_non_empty("SYSSUR_OIDC_AUDIENCE");
        let jwks_uri = env_non_empty("SYSSUR_OIDC_JWKS_URI");
        let jwks_json = env_non_empty("SYSSUR_OIDC_JWKS_JSON");
        let hs_secret = env_non_empty("SYSSUR_JWT_SECRET").map(|s| s.into_bytes());

        let static_jwks = match jwks_json {
            Some(spec) => {
                let raw_json = if let Some(path) = spec.strip_prefix('@') {
                    std::fs::read_to_string(path).map_err(|e| {
                        AuthError::InvalidConfig(format!(
                            "failed to read SYSSUR_OIDC_JWKS_JSON file '{path}': {e}"
                        ))
                    })?
                } else {
                    spec
                };
                let parsed = serde_json::from_str::<JwkSet>(&raw_json).map_err(|e| {
                    AuthError::InvalidConfig(format!("invalid SYSSUR_OIDC_JWKS_JSON: {e}"))
                })?;
                Some(parsed)
            }
            None => None,
        };

        let mode = match env_non_empty("SYSSUR_AUTH_MODE") {
            Some(raw) => AuthMode::parse(&raw)?,
            None => {
                if issuer.is_some()
                    || jwks_uri.is_some()
                    || static_jwks.is_some()
                    || hs_secret.is_some()
                {
                    AuthMode::Required
                } else {
                    AuthMode::Disabled
                }
            }
        };

        let mut cfg = Self {
            mode,
            issuer,
            audience,
            jwks_uri,
            static_jwks,
            hs_secret,
            roles_claim: env_non_empty("SYSSUR_AUTH_ROLES_CLAIM"),
            groups_claim: env_non_empty("SYSSUR_AUTH_GROUPS_CLAIM"),
            ..Self::default()
        };

        if let Some(skew) = env_non_empty("SYSSUR_AUTH_CLOCK_SKEW_SECS") {
            cfg.clock_skew_secs = skew.parse::<u64>().map_err(|e| {
                AuthError::InvalidConfig(format!("invalid SYSSUR_AUTH_CLOCK_SKEW_SECS: {e}"))
            })?;
        }
        if let Some(ttl) = env_non_empty("SYSSUR_AUTH_JWKS_TTL_SECS") {
            cfg.jwks_cache_ttl_secs = ttl.parse::<u64>().map_err(|e| {
                AuthError::InvalidConfig(format!("invalid SYSSUR_AUTH_JWKS_TTL_SECS: {e}"))
            })?;
        }
        let _ = auth_http_timeout_from_env()?;

        Ok(cfg)
    }

    fn validate_sources(&self) -> Result<(), AuthError> {
        if self.mode != AuthMode::Disabled
            && self.issuer.is_none()
            && self.jwks_uri.is_none()
            && self.static_jwks.is_none()
            && self.hs_secret.is_none()
        {
            return Err(AuthError::InvalidConfig(
                "auth is enabled but no issuer, jwks_uri, static_jwks, or hs_secret is configured"
                    .to_string(),
            ));
        }
        Ok(())
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn auth_http_timeout_from_env() -> Result<Duration, AuthError> {
    let seconds = match env_non_empty("SYSSUR_AUTH_HTTP_TIMEOUT_SECS") {
        Some(raw) => raw.parse::<u64>().map_err(|error| {
            AuthError::InvalidConfig(format!("invalid SYSSUR_AUTH_HTTP_TIMEOUT_SECS: {error}"))
        })?,
        None => 10,
    };
    if seconds == 0 {
        return Err(AuthError::InvalidConfig(
            "SYSSUR_AUTH_HTTP_TIMEOUT_SECS must be greater than zero".to_string(),
        ));
    }
    Ok(Duration::from_secs(seconds))
}

#[derive(Default)]
struct JwksCache {
    jwks_uri: Option<String>,
    keys: Option<JwkSet>,
    fetched_at: Option<Instant>,
    last_attempt_at: Option<Instant>,
    last_error: Option<AuthError>,
}

struct ValidatorInner {
    config: AuthConfig,
    cache: RwLock<JwksCache>,
    refresh: Mutex<()>,
    jwks_http_timeout: Duration,
}

/// Thread-safe, clonable JWT/OIDC token validator with JWKS caching & key-rotation refresh.
#[derive(Clone)]
pub struct TokenValidator {
    inner: Arc<ValidatorInner>,
}

impl TokenValidator {
    /// Constructs a disabled validator that always returns [`UserIdentity::anonymous()`].
    pub fn disabled() -> Self {
        Self {
            inner: Arc::new(ValidatorInner {
                config: AuthConfig::default(),
                cache: RwLock::new(JwksCache::default()),
                refresh: Mutex::new(()),
                jwks_http_timeout: Duration::from_secs(10),
            }),
        }
    }

    /// Constructs a validator from `config`, validating that key sources are present if enabled.
    pub fn new(config: AuthConfig) -> Result<Self, AuthError> {
        let timeout = auth_http_timeout_from_env()?;
        Self::new_with_http_timeout(config, timeout)
    }

    /// Constructs a validator with an explicit OIDC/JWKS transport deadline.
    pub fn new_with_http_timeout(
        config: AuthConfig,
        jwks_http_timeout: Duration,
    ) -> Result<Self, AuthError> {
        if jwks_http_timeout.is_zero() {
            return Err(AuthError::InvalidConfig(
                "JWKS HTTP timeout must be greater than zero".to_string(),
            ));
        }
        config.validate_sources()?;
        let initial_uri = config.jwks_uri.clone();
        Ok(Self {
            inner: Arc::new(ValidatorInner {
                config,
                cache: RwLock::new(JwksCache {
                    jwks_uri: initial_uri,
                    ..JwksCache::default()
                }),
                refresh: Mutex::new(()),
                jwks_http_timeout,
            }),
        })
    }

    /// Active enforcement mode.
    pub fn mode(&self) -> AuthMode {
        self.inner.config.mode
    }

    /// Active auth configuration.
    pub fn config(&self) -> &AuthConfig {
        &self.inner.config
    }

    /// Extracts the token string from a case-insensitive `Authorization: Bearer <token>` header.
    pub fn extract_bearer_token(auth_header: Option<&str>) -> Option<&str> {
        let raw = auth_header?.trim();
        let (scheme, token) = raw.split_once(char::is_whitespace)?;
        if scheme.eq_ignore_ascii_case("bearer") {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        None
    }

    /// Authenticates an incoming HTTP or WebSocket request according to `self.mode()`.
    ///
    /// Invalid tokens always return `Err`, even when [`AuthMode::Optional`] is active.
    pub async fn authenticate_request(
        &self,
        auth_header: Option<&str>,
        query_token: Option<&str>,
    ) -> Result<UserIdentity, AuthError> {
        if self.inner.config.mode == AuthMode::Disabled {
            return Ok(UserIdentity::anonymous());
        }

        let bearer = Self::extract_bearer_token(auth_header).map(str::to_string);
        let fallback = query_token
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        let token = bearer.or(fallback);

        match token {
            Some(tok) => self.validate_token(&tok).await,
            None => match self.inner.config.mode {
                AuthMode::Disabled | AuthMode::Optional => Ok(UserIdentity::anonymous()),
                AuthMode::Required => Err(AuthError::MissingToken),
            },
        }
    }

    /// Cryptographically verifies `token` and validates standard OIDC/JWT claims.
    pub async fn validate_token(&self, token: &str) -> Result<UserIdentity, AuthError> {
        let mut parts = token.split('.');
        let header_b64 = parts
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AuthError::MalformedToken("missing header segment".to_string()))?;
        let payload_b64 = parts
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AuthError::MalformedToken("missing payload segment".to_string()))?;
        let sig_b64 = parts
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AuthError::MalformedToken("missing signature segment".to_string()))?;
        if parts.next().is_some() {
            return Err(AuthError::MalformedToken(
                "JWT must contain exactly 3 dot-separated segments".to_string(),
            ));
        }

        let header_bytes = decode_b64u(header_b64)?;
        let header: JwtHeader = serde_json::from_slice(&header_bytes)
            .map_err(|e| AuthError::MalformedToken(format!("invalid JWT header JSON: {e}")))?;

        let alg = JwtAlgorithm::parse_alg(&header.alg)?;
        if !self.inner.config.allowed_algorithms.contains(&alg) {
            return Err(AuthError::UnsupportedAlgorithm(header.alg));
        }

        let payload_bytes = decode_b64u(payload_b64)?;
        let sig_bytes = decode_b64u(sig_b64)?;
        let signing_input = format!("{header_b64}.{payload_b64}");

        self.verify_signature(
            alg,
            header.kid.as_deref(),
            signing_input.as_bytes(),
            &sig_bytes,
        )
        .await?;

        let raw_claims: RawJwtClaims = serde_json::from_slice(&payload_bytes)
            .map_err(|e| AuthError::MalformedToken(format!("invalid JWT payload JSON: {e}")))?;

        self.validate_claims(&raw_claims)?;

        UserIdentity::from_raw_claims(
            raw_claims,
            self.inner.config.roles_claim.as_deref(),
            self.inner.config.groups_claim.as_deref(),
        )
    }

    async fn verify_signature(
        &self,
        alg: JwtAlgorithm,
        kid: Option<&str>,
        signing_input: &[u8],
        sig_bytes: &[u8],
    ) -> Result<(), AuthError> {
        if alg.is_symmetric() {
            if let Some(secret) = &self.inner.config.hs_secret {
                if verify_hmac(alg, secret, signing_input, sig_bytes).is_ok() {
                    return Ok(());
                }
                if let Some(static_jwks) = &self.inner.config.static_jwks {
                    if verify_against_jwks(alg, kid, static_jwks, signing_input, sig_bytes)? {
                        return Ok(());
                    }
                }
                return Err(AuthError::InvalidSignature);
            }
            if let Some(static_jwks) = &self.inner.config.static_jwks {
                if verify_against_jwks(alg, kid, static_jwks, signing_input, sig_bytes)? {
                    return Ok(());
                }
                return Err(AuthError::KeyNotFound(
                    kid.unwrap_or("<no kid>").to_string(),
                ));
            }
            return Err(AuthError::KeyNotFound(
                "no HMAC secret or static oct JWK configured".to_string(),
            ));
        }

        // 1. Check static JWKS first if present.
        if let Some(static_jwks) = &self.inner.config.static_jwks {
            if verify_against_jwks(alg, kid, static_jwks, signing_input, sig_bytes)? {
                return Ok(());
            }
        }

        // 2. Try cached or fetched remote JWKS if issuer or jwks_uri is configured.
        let has_remote = self.inner.config.jwks_uri.is_some() || self.inner.config.issuer.is_some();
        if !has_remote {
            return Err(AuthError::KeyNotFound(
                kid.unwrap_or("<no kid>").to_string(),
            ));
        }

        let jwks = self.get_or_fetch_remote_jwks(false).await?;
        if verify_against_jwks(alg, kid, &jwks, signing_input, sig_bytes)? {
            return Ok(());
        }

        // 3. Key rotation support: refresh once if last fetch was >= 1 second ago.
        let refreshed_jwks = self.get_or_fetch_remote_jwks(true).await?;
        if verify_against_jwks(alg, kid, &refreshed_jwks, signing_input, sig_bytes)? {
            return Ok(());
        }

        Err(AuthError::KeyNotFound(
            kid.unwrap_or("<no kid>").to_string(),
        ))
    }

    async fn get_or_fetch_remote_jwks(&self, force_refresh: bool) -> Result<JwkSet, AuthError> {
        let ttl = Duration::from_secs(self.inner.config.jwks_cache_ttl_secs);
        let min_retry = Duration::from_secs(1);
        {
            let guard = self.inner.cache.read().await;
            if let (Some(keys), Some(fetched_at)) = (&guard.keys, guard.fetched_at) {
                let elapsed = fetched_at.elapsed();
                if (!force_refresh && elapsed < ttl) || (force_refresh && elapsed < min_retry) {
                    return Ok(keys.clone());
                }
            }
            if guard
                .last_attempt_at
                .is_some_and(|attempted| attempted.elapsed() < min_retry)
            {
                if let Some(error) = &guard.last_error {
                    return Err(error.clone());
                }
            }
        }

        let _refresh = self.inner.refresh.lock().await;
        {
            let guard = self.inner.cache.read().await;
            if let (Some(keys), Some(fetched_at)) = (&guard.keys, guard.fetched_at) {
                let elapsed = fetched_at.elapsed();
                if (!force_refresh && elapsed < ttl) || (force_refresh && elapsed < min_retry) {
                    return Ok(keys.clone());
                }
            }
            if guard
                .last_attempt_at
                .is_some_and(|attempted| attempted.elapsed() < min_retry)
            {
                if let Some(error) = &guard.last_error {
                    return Err(error.clone());
                }
            }
        }

        {
            let mut guard = self.inner.cache.write().await;
            guard.last_attempt_at = Some(Instant::now());
            guard.last_error = None;
        }

        let timeout = self.inner.jwks_http_timeout;
        let result = async {
            let jwks_uri = match self.inner.cache.read().await.jwks_uri.clone() {
                Some(uri) => uri,
                None => {
                    let issuer = self.inner.config.issuer.as_deref().ok_or_else(|| {
                        AuthError::InvalidConfig("missing OIDC issuer and jwks_uri".to_string())
                    })?;
                    crate::jwk::fetch_oidc_discovery_with_timeout(issuer, timeout)
                        .await?
                        .jwks_uri
                }
            };

            let fetched = crate::jwk::fetch_jwks_with_timeout(&jwks_uri, timeout).await?;
            Ok::<_, AuthError>((jwks_uri, fetched))
        }
        .await;

        match result {
            Ok((jwks_uri, fetched)) => {
                {
                    let mut guard = self.inner.cache.write().await;
                    guard.jwks_uri = Some(jwks_uri.clone());
                    guard.keys = Some(fetched.clone());
                    guard.fetched_at = Some(Instant::now());
                    guard.last_error = None;
                }
                tracing::debug!(jwks_uri = %jwks_uri, keys = fetched.keys.len(), "refreshed OIDC JWKS");
                Ok(fetched)
            }
            Err(error) => {
                let mut guard = self.inner.cache.write().await;
                guard.last_error = Some(error.clone());
                Err(error)
            }
        }
    }

    fn validate_claims(&self, claims: &RawJwtClaims) -> Result<(), AuthError> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let skew = self.inner.config.clock_skew_secs as i64;

        match claims.exp {
            Some(exp) => {
                if now.saturating_sub(skew) >= exp {
                    return Err(AuthError::TokenExpired { exp, now });
                }
            }
            None if self.inner.config.require_exp => {
                return Err(AuthError::MalformedToken(
                    "JWT is missing required 'exp' claim".to_string(),
                ));
            }
            None => {}
        }

        if let Some(nbf) = claims.nbf {
            if now.saturating_add(skew) < nbf {
                return Err(AuthError::TokenNotYetValid { nbf, now });
            }
        }

        if let Some(expected_iss) = self.inner.config.issuer.as_deref() {
            let actual = claims.iss.as_deref();
            if actual != Some(expected_iss) {
                return Err(AuthError::InvalidIssuer {
                    expected: expected_iss.to_string(),
                    actual: claims.iss.clone(),
                });
            }
        }

        if let Some(expected_aud) = self.inner.config.audience.as_deref() {
            let matches = claims
                .aud
                .as_ref()
                .is_some_and(|aud| aud.contains(expected_aud));
            if !matches {
                return Err(AuthError::InvalidAudience {
                    expected: expected_aud.to_string(),
                });
            }
        }

        Ok(())
    }
}

/// Returns `Ok(true)` if signature verified against a matching key, `Ok(false)` if no matching
/// key ID was present in `jwks`, and `Err(InvalidSignature)` if a matching `kid` failed verification.
fn verify_against_jwks(
    alg: JwtAlgorithm,
    kid: Option<&str>,
    jwks: &JwkSet,
    signing_input: &[u8],
    sig_bytes: &[u8],
) -> Result<bool, AuthError> {
    if let Some(wanted_kid) = kid {
        let mut saw_kid = false;
        for jwk in &jwks.keys {
            if jwk.kid.as_deref() == Some(wanted_kid) {
                saw_kid = true;
                if verify_with_jwk(alg, jwk, signing_input, sig_bytes).is_ok() {
                    return Ok(true);
                }
            }
        }
        if saw_kid {
            return Err(AuthError::InvalidSignature);
        }
        return Ok(false);
    }

    if jwks.keys.is_empty() {
        return Ok(false);
    }
    for jwk in &jwks.keys {
        if verify_with_jwk(alg, jwk, signing_input, sig_bytes).is_ok() {
            return Ok(true);
        }
    }
    Err(AuthError::InvalidSignature)
}
