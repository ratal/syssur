//! Browser `Origin` / `Host` validation shared by the HTTP, WebSocket and MCP endpoints.
//!
//! Any web page can make a visitor's browser send requests to a server on that visitor's
//! machine. Without these checks, a server running with authentication disabled is
//! reachable from every site the user opens, either directly or through DNS rebinding.
#![warn(missing_docs)]

use std::collections::BTreeSet;
use thiserror::Error;

/// Comma-separated list of additional browser origins allowed to call the server.
pub const ALLOWED_ORIGINS_ENV: &str = "SYSSUR_ALLOWED_ORIGINS";

/// Classified origin-policy configuration or request rejection.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum OriginPolicyError {
    /// An allowlist entry is malformed or uses an unsupported wildcard scheme.
    #[error(
        "{ALLOWED_ORIGINS_ENV}: '{value}' is not an http(s)://host[:port] origin (wildcards are not supported)"
    )]
    InvalidOrigin {
        /// Invalid allowlist entry.
        value: String,
    },
    /// A browser `Origin` is not local or configured.
    #[error("origin {origin:?} is not allowed; add it to {ALLOWED_ORIGINS_ENV}")]
    OriginRejected {
        /// Rejected origin header.
        origin: String,
    },
    /// A `Host` header is not local or configured while DNS-rebinding protection is enabled.
    #[error("host {host:?} is not allowed; add it to {ALLOWED_ORIGINS_ENV}")]
    HostRejected {
        /// Rejected host header.
        host: String,
    },
}

/// Decides which browser origins and `Host` headers a local-first server accepts.
///
/// Loopback origins (any port) and VS Code webviews are always accepted. Every other
/// origin must be configured. Native clients send no `Origin` header and are unaffected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OriginPolicy {
    allowed: BTreeSet<String>,
    require_known_host: bool,
}

impl OriginPolicy {
    /// Reads additional origins from [`ALLOWED_ORIGINS_ENV`].
    pub fn from_env() -> Result<Self, String> {
        Self::from_env_typed().map_err(OriginPolicyError::into)
    }

    /// Reads additional origins with classifiable configuration errors.
    pub fn from_env_typed() -> Result<Self, OriginPolicyError> {
        Self::from_list_typed(&std::env::var(ALLOWED_ORIGINS_ENV).unwrap_or_default())
    }

    /// Parses a comma-separated list of `scheme://host[:port]` origins.
    pub fn from_list(raw: &str) -> Result<Self, String> {
        Self::from_list_typed(raw).map_err(OriginPolicyError::into)
    }

    /// Parses an origin list with classifiable configuration errors.
    pub fn from_list_typed(raw: &str) -> Result<Self, OriginPolicyError> {
        let mut allowed = BTreeSet::new();
        for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let origin = entry.trim_end_matches('/').to_ascii_lowercase();
            let valid = split_origin(&origin).is_some_and(|(scheme, authority)| {
                matches!(scheme, "http" | "https")
                    && !authority.is_empty()
                    && !authority.contains(['/', '*', '@', '?', '#'])
            });
            if !valid {
                return Err(OriginPolicyError::InvalidOrigin {
                    value: entry.to_string(),
                });
            }
            allowed.insert(origin);
        }
        Ok(Self {
            allowed,
            require_known_host: false,
        })
    }

    /// Also rejects requests whose `Host` is neither loopback nor a configured origin.
    ///
    /// Same-origin `GET`s carry no `Origin`, so this is what stops a DNS-rebinding page
    /// from reading data. Enable it when listening on loopback without authentication.
    #[must_use]
    pub fn requiring_known_host(mut self, required: bool) -> Self {
        self.require_known_host = required;
        self
    }

    /// Whether a browser page served from `origin` may call this server.
    pub fn allows_origin(&self, origin: &str) -> bool {
        let origin = origin.trim().to_ascii_lowercase();
        let Some((scheme, authority)) = split_origin(&origin) else {
            return false;
        };
        match scheme {
            "vscode-webview" => true,
            "http" | "https" => is_loopback_authority(authority) || self.allowed.contains(&origin),
            _ => false,
        }
    }

    /// Whether a request addressed to `host` (the `Host` header) may be served.
    pub fn allows_host(&self, host: Option<&str>) -> bool {
        if !self.require_known_host {
            return true;
        }
        let Some(host) = host.map(|h| h.trim().to_ascii_lowercase()) else {
            return true;
        };
        is_loopback_authority(&host)
            || self
                .allowed
                .iter()
                .filter_map(|origin| split_origin(origin))
                .any(|(_, authority)| authority == host)
    }

    /// Checks both headers, returning a user-facing explanation when the request is rejected.
    pub fn check(&self, origin: Option<&str>, host: Option<&str>) -> Result<(), String> {
        self.check_typed(origin, host)
            .map_err(OriginPolicyError::into)
    }

    /// Checks both headers with a machine-classifiable rejection.
    pub fn check_typed(
        &self,
        origin: Option<&str>,
        host: Option<&str>,
    ) -> Result<(), OriginPolicyError> {
        if let Some(origin) = origin.filter(|origin| !self.allows_origin(origin)) {
            return Err(OriginPolicyError::OriginRejected {
                origin: origin.to_string(),
            });
        } else if !self.allows_host(host) {
            return Err(OriginPolicyError::HostRejected {
                host: host.unwrap_or("").to_string(),
            });
        }
        Ok(())
    }
}

impl From<OriginPolicyError> for String {
    fn from(error: OriginPolicyError) -> Self {
        error.to_string()
    }
}

fn split_origin(origin: &str) -> Option<(&str, &str)> {
    origin.split_once("://")
}

/// Accepts `localhost`, `127.0.0.0/8` and `[::1]`, each with an optional port.
fn is_loopback_authority(authority: &str) -> bool {
    if let Ok(addr) = authority.parse::<std::net::SocketAddr>() {
        return addr.ip().is_loopback();
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(':') && port.parse::<u16>().is_ok() => host,
        _ => authority,
    };
    host == "localhost"
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_webviews_and_configured_origins_are_allowed() {
        let policy =
            OriginPolicy::from_list("https://ratal.github.io/, https://Model.example:8443")
                .expect("valid origins");
        for allowed in [
            "http://localhost",
            "http://localhost:8080",
            "https://127.0.0.1:9000",
            "http://[::1]:8080",
            "vscode-webview://0abc",
            "https://ratal.github.io",
            "https://model.example:8443",
        ] {
            assert!(policy.allows_origin(allowed), "{allowed}");
        }
        for rejected in [
            "null",
            "",
            "https://evil.example",
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example",
            "http://localhost@evil.example",
            "http://ratal.github.io",
            "https://model.example",
            "file://localhost",
        ] {
            assert!(!policy.allows_origin(rejected), "{rejected}");
        }
    }

    #[test]
    fn known_host_check_blocks_dns_rebinding() {
        let open = OriginPolicy::from_list("https://model.example").expect("valid origin");
        assert!(open.allows_host(Some("evil.example:8090")));

        let strict = open.requiring_known_host(true);
        for allowed in ["127.0.0.1:8090", "localhost", "[::1]:8090", "model.example"] {
            assert!(strict.allows_host(Some(allowed)), "{allowed}");
        }
        assert!(!strict.allows_host(Some("evil.example:8090")));
        assert!(strict.check(None, Some("evil.example:8090")).is_err());
    }

    #[test]
    fn wildcards_and_malformed_origins_are_configuration_errors() {
        for invalid in ["*", "https://*.example", "model.example", "https://a/path"] {
            assert!(
                matches!(
                    OriginPolicy::from_list_typed(invalid),
                    Err(OriginPolicyError::InvalidOrigin { .. })
                ),
                "{invalid}"
            );
        }
    }

    #[test]
    fn rejection_errors_are_classified_and_keep_messages() {
        let legacy: Result<OriginPolicy, String> = OriginPolicy::from_list("");
        assert!(legacy.is_ok());
        let policy = OriginPolicy::from_list("")
            .unwrap()
            .requiring_known_host(true);
        assert!(matches!(
            policy.check_typed(Some("https://evil.example"), Some("localhost:8090")),
            Err(OriginPolicyError::OriginRejected { .. })
        ));
        assert!(matches!(
            policy.check_typed(None, Some("evil.example:8090")),
            Err(OriginPolicyError::HostRejected { .. })
        ));
    }
}
