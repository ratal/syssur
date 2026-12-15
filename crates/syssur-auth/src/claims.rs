//! JWT header, raw OIDC/JWT claim deserialization, and normalized [`UserIdentity`].

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::AuthError;

/// Decoded JOSE header from the first segment of a compact JWT/JWS.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwtHeader {
    pub alg: String,
    #[serde(default)]
    pub kid: Option<String>,
    #[serde(default)]
    pub typ: Option<String>,
}

/// JWT `aud` claim representation supporting either a single string or a list of strings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Audience {
    Single(String),
    Multiple(Vec<String>),
}

impl Audience {
    /// Returns `true` if `expected` matches any configured audience entry.
    pub fn contains(&self, expected: &str) -> bool {
        match self {
            Audience::Single(val) => val == expected,
            Audience::Multiple(vals) => vals.iter().any(|v| v == expected),
        }
    }
}

/// Keycloak-style `realm_access` nested roles container.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeycloakRealmAccess {
    #[serde(default)]
    pub roles: Vec<String>,
}

/// Raw JSON payload decoded from an OIDC ID token or JWT access token.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RawJwtClaims {
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub iss: Option<String>,
    #[serde(default)]
    pub aud: Option<Audience>,
    #[serde(default)]
    pub exp: Option<i64>,
    #[serde(default)]
    pub nbf: Option<i64>,
    #[serde(default)]
    pub iat: Option<i64>,
    #[serde(default)]
    pub jti: Option<String>,
    #[serde(default)]
    pub azp: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub email_verified: Option<bool>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub preferred_username: Option<String>,
    #[serde(default)]
    pub given_name: Option<String>,
    #[serde(default)]
    pub family_name: Option<String>,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub scp: Vec<String>,
    #[serde(default)]
    pub realm_access: Option<KeycloakRealmAccess>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Normalized authenticated (or anonymous) session identity propagated into `syssur-server`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserIdentity {
    pub subject: String,
    #[serde(default)]
    pub issuer: Option<String>,
    pub display_name: String,
    #[serde(default)]
    pub preferred_username: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub email_verified: bool,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub groups: Vec<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub token_id: Option<String>,
    #[serde(default)]
    pub issued_at: Option<i64>,
    #[serde(default)]
    pub expires_at: Option<i64>,
    pub authenticated: bool,
}

impl UserIdentity {
    /// Returns the fallback unauthenticated identity used when auth is disabled or optional.
    pub fn anonymous() -> Self {
        Self {
            subject: "anonymous".to_string(),
            issuer: None,
            display_name: "Anonymous".to_string(),
            preferred_username: None,
            email: None,
            email_verified: false,
            roles: Vec::new(),
            groups: Vec::new(),
            scopes: Vec::new(),
            token_id: None,
            issued_at: None,
            expires_at: None,
            authenticated: false,
        }
    }

    /// Normalizes verified [`RawJwtClaims`] into a [`UserIdentity`].
    pub fn from_raw_claims(
        raw: RawJwtClaims,
        roles_claim: Option<&str>,
        groups_claim: Option<&str>,
    ) -> Result<Self, AuthError> {
        let subject = raw
            .sub
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(AuthError::MissingSubject)?
            .to_string();

        let preferred_username = non_empty_trimmed(raw.preferred_username.as_deref());
        let email = non_empty_trimmed(raw.email.as_deref());
        let display_name = non_empty_trimmed(raw.name.as_deref())
            .or_else(|| preferred_username.clone())
            .or_else(|| email.clone())
            .unwrap_or_else(|| subject.clone());

        let mut roles = Vec::new();
        for role in &raw.roles {
            push_unique(&mut roles, role);
        }
        if let Some(realm) = &raw.realm_access {
            for role in &realm.roles {
                push_unique(&mut roles, role);
            }
        }
        if let Some(path) = roles_claim.map(str::trim).filter(|p| !p.is_empty()) {
            for role in extract_claim_strings(&raw, path) {
                push_unique(&mut roles, &role);
            }
        }

        let mut groups = Vec::new();
        for group in &raw.groups {
            push_unique(&mut groups, group);
        }
        if let Some(path) = groups_claim.map(str::trim).filter(|p| !p.is_empty()) {
            for group in extract_claim_strings(&raw, path) {
                push_unique(&mut groups, &group);
            }
        }

        let mut scopes = Vec::new();
        if let Some(scope_str) = &raw.scope {
            for tok in scope_str.split_whitespace() {
                push_unique(&mut scopes, tok);
            }
        }
        for tok in &raw.scp {
            push_unique(&mut scopes, tok);
        }

        Ok(Self {
            subject,
            issuer: non_empty_trimmed(raw.iss.as_deref()),
            display_name,
            preferred_username,
            email,
            email_verified: raw.email_verified.unwrap_or(false),
            roles,
            groups,
            scopes,
            token_id: non_empty_trimmed(raw.jti.as_deref()),
            issued_at: raw.iat,
            expires_at: raw.exp,
            authenticated: true,
        })
    }

    /// Returns `(author_name, author_email)` suitable for Git snapshot commit attribution.
    pub fn git_author(&self) -> (String, String) {
        let name = if self.display_name.trim().is_empty() {
            self.subject.clone()
        } else {
            self.display_name.clone()
        };
        let email = match self
            .email
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
        {
            Some(email) => email.to_string(),
            None => {
                let sanitized_sub: String = self
                    .subject
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                            c
                        } else {
                            '-'
                        }
                    })
                    .collect();
                let local = if sanitized_sub.is_empty() {
                    "user"
                } else {
                    sanitized_sub.as_str()
                };
                format!("{local}@syssur.local")
            }
        };
        (name, email)
    }

    /// Returns `true` if this identity carries the given role (case-insensitive).
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r.eq_ignore_ascii_case(role))
    }

    /// Returns `true` if this identity belongs to the given group (case-insensitive).
    pub fn has_group(&self, group: &str) -> bool {
        self.groups.iter().any(|g| g.eq_ignore_ascii_case(group))
    }

    /// Returns `true` if this identity carries the given OAuth2/OIDC scope (exact match).
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }
}

fn non_empty_trimmed(val: Option<&str>) -> Option<String> {
    val.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn push_unique(target: &mut Vec<String>, candidate: &str) {
    let trimmed = candidate.trim();
    if !trimmed.is_empty() && !target.iter().any(|existing| existing == trimmed) {
        target.push(trimmed.to_string());
    }
}

fn lookup_nested_value<'a>(root: &'a BTreeMap<String, Value>, path: &str) -> Option<&'a Value> {
    let mut segments = path.split('.');
    let first = segments.next()?;
    let mut current = root.get(first)?;
    for seg in segments {
        current = current.get(seg)?;
    }
    Some(current)
}

fn extract_claim_strings(raw: &RawJwtClaims, path: &str) -> Vec<String> {
    if path == "roles" {
        return raw.roles.clone();
    }
    if path == "groups" {
        return raw.groups.clone();
    }
    if path == "realm_access.roles" {
        return raw
            .realm_access
            .as_ref()
            .map(|r| r.roles.clone())
            .unwrap_or_default();
    }
    let Some(val) = lookup_nested_value(&raw.extra, path) else {
        return Vec::new();
    };
    match val {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
        Value::String(s) => s
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}
