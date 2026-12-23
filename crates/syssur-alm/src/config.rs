use crate::model::{AlmError, AlmItemKind, AlmProviderKind};
use crate::sync::{ConflictResolution, SyncDirection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum AlmAuthConfig {
    #[default]
    None,
    Basic {
        #[serde(default)]
        username: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password_env: Option<String>,
    },
    Bearer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token_env: Option<String>,
    },
    #[serde(rename = "oauth2")]
    OAuth2 {
        #[serde(default)]
        auth_url: String,
        #[serde(default)]
        token_url: String,
        #[serde(default)]
        client_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_secret_env: Option<String>,
        #[serde(default)]
        scopes: Vec<String>,
        #[serde(default = "default_true")]
        use_pkce: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        redirect_port: Option<u16>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmCredentials {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_unix: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackerMapping {
    pub tracker_id: String,
    #[serde(default)]
    pub tracker_name: String,
    #[serde(default)]
    pub item_kind: AlmItemKind,
    #[serde(default = "default_target_file")]
    pub target_file: String,
    #[serde(default = "default_target_package")]
    pub target_package: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_id_prefix: Option<String>,
    #[serde(default = "default_true")]
    pub is_usage: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_constraint_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assume_constraint_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint_expr_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sysml_id_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cbql_filter: Option<String>,
    #[serde(default = "default_true")]
    pub sync_traces: bool,
}

fn default_target_file() -> String {
    "requirements.sysml".to_string()
}

fn default_target_package() -> String {
    "Requirements".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for TrackerMapping {
    fn default() -> Self {
        Self {
            tracker_id: String::new(),
            tracker_name: "Requirements".to_string(),
            item_kind: AlmItemKind::Requirement,
            target_file: default_target_file(),
            target_package: default_target_package(),
            short_id_prefix: Some("CB".to_string()),
            is_usage: true,
            require_constraint_field: None,
            assume_constraint_field: None,
            constraint_expr_field: None,
            sysml_id_field: None,
            cbql_filter: None,
            sync_traces: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmAutomationConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_auto_direction")]
    pub direction: SyncDirection,
    #[serde(default)]
    pub conflict_strategy: ConflictResolution,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_interval_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_secret_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default)]
    pub auto_commit_git: bool,
}

fn default_auto_direction() -> SyncDirection {
    SyncDirection::Pull
}

impl Default for AlmAutomationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            direction: default_auto_direction(),
            conflict_strategy: ConflictResolution::Skip,
            schedule_interval_secs: None,
            webhook_secret_env: Some("SYSSUR_ALM_WEBHOOK_SECRET".to_string()),
            project_id: None,
            auto_commit_git: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmConnectionProfile {
    pub name: String,
    #[serde(default)]
    pub provider: AlmProviderKind,
    #[serde(default)]
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default)]
    pub auth: AlmAuthConfig,
    #[serde(default)]
    pub trackers: Vec<TrackerMapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reqif_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oslc_catalog_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<AlmAutomationConfig>,
}

impl Default for AlmConnectionProfile {
    fn default() -> Self {
        Self {
            name: "codebeamer".to_string(),
            provider: AlmProviderKind::Codebeamer,
            base_url: "https://codebeamer.example.com".to_string(),
            project_id: None,
            auth: AlmAuthConfig::Basic {
                username: String::new(),
                password_env: Some("CODEBEAMER_PASSWORD".to_string()),
            },
            trackers: vec![TrackerMapping::default()],
            reqif_path: None,
            oslc_catalog_url: None,
            automation: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmWorkspaceConfig {
    #[serde(default)]
    pub connections: Vec<AlmConnectionProfile>,
}

impl AlmWorkspaceConfig {
    pub fn to_json_pretty(&self) -> Result<String, AlmError> {
        serde_json::to_string_pretty(self)
            .map_err(|e| AlmError::Parse(format!("Failed to serialize ALM config: {e}")))
    }

    pub fn from_json_str(raw: &str) -> Result<Self, AlmError> {
        serde_json::from_str(raw)
            .map_err(|e| AlmError::Parse(format!("Failed to parse ALM config: {e}")))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_workspace(root: &std::path::Path) -> Result<Self, AlmError> {
        let path = root.join(".syssur").join("alm.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| AlmError::Io(format!("Failed to read {}: {e}", path.display())))?;
        Self::from_json_str(&raw)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_to_workspace(
        &self,
        root: &std::path::Path,
    ) -> Result<std::path::PathBuf, AlmError> {
        let dir = root.join(".syssur");
        std::fs::create_dir_all(&dir)
            .map_err(|e| AlmError::Io(format!("Failed to create {}: {e}", dir.display())))?;
        let path = dir.join("alm.json");
        let json = self.to_json_pretty()?;
        std::fs::write(&path, json)
            .map_err(|e| AlmError::Io(format!("Failed to write {}: {e}", path.display())))?;
        Ok(path)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmSecretStore {
    #[serde(default)]
    pub entries: BTreeMap<String, AlmCredentials>,
}

impl AlmSecretStore {
    pub fn resolve_credentials(
        &self,
        profile: &AlmConnectionProfile,
        runtime: &AlmCredentials,
    ) -> AlmCredentials {
        let persisted = self.entries.get(&profile.name);
        let username = runtime
            .username
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| match &profile.auth {
                AlmAuthConfig::Basic { username, .. } if !username.trim().is_empty() => {
                    Some(username.trim().to_string())
                }
                _ => None,
            })
            .or_else(|| {
                env_non_empty(match profile.provider {
                    AlmProviderKind::Codebeamer => "CODEBEAMER_USER",
                    AlmProviderKind::Oslc => "OSLC_USER",
                    AlmProviderKind::ReqIf => "ALM_USER",
                })
            })
            .or_else(|| persisted.and_then(|c| c.username.clone()));
        let mut out = AlmCredentials {
            username,
            ..Default::default()
        };

        // Password resolution
        let custom_pass_env = match &profile.auth {
            AlmAuthConfig::Basic { password_env, .. } => password_env.as_deref(),
            _ => None,
        };
        out.password = runtime
            .password
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| custom_pass_env.and_then(env_non_empty))
            .or_else(|| {
                env_non_empty(match profile.provider {
                    AlmProviderKind::Codebeamer => "CODEBEAMER_PASSWORD",
                    AlmProviderKind::Oslc => "OSLC_PASSWORD",
                    AlmProviderKind::ReqIf => "ALM_PASSWORD",
                })
            })
            .or_else(|| persisted.and_then(|c| c.password.clone()));

        // Bearer token resolution
        let custom_tok_env = match &profile.auth {
            AlmAuthConfig::Bearer { token_env } => token_env.as_deref(),
            _ => None,
        };
        out.token = runtime
            .token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| custom_tok_env.and_then(env_non_empty))
            .or_else(|| {
                env_non_empty(match profile.provider {
                    AlmProviderKind::Codebeamer => "CODEBEAMER_TOKEN",
                    AlmProviderKind::Oslc => "OSLC_TOKEN",
                    AlmProviderKind::ReqIf => "ALM_TOKEN",
                })
            })
            .or_else(|| persisted.and_then(|c| c.token.clone()));

        out.refresh_token = runtime
            .refresh_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| persisted.and_then(|c| c.refresh_token.clone()));

        out.expires_at_unix = runtime
            .expires_at_unix
            .or_else(|| persisted.and_then(|c| c.expires_at_unix));

        let custom_secret_env = match &profile.auth {
            AlmAuthConfig::OAuth2 {
                client_secret_env, ..
            } => client_secret_env.as_deref(),
            _ => None,
        };
        out.client_secret = runtime
            .client_secret
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| custom_secret_env.and_then(env_non_empty))
            .or_else(|| {
                env_non_empty(match profile.provider {
                    AlmProviderKind::Codebeamer => "CODEBEAMER_CLIENT_SECRET",
                    AlmProviderKind::Oslc => "OSLC_CLIENT_SECRET",
                    AlmProviderKind::ReqIf => "ALM_CLIENT_SECRET",
                })
            })
            .or_else(|| persisted.and_then(|c| c.client_secret.clone()));

        out
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_path(path: &std::path::Path) -> Result<Self, AlmError> {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(AlmError::Io(format!(
                    "Failed to read {}: {e}",
                    path.display()
                )));
            }
        };
        serde_json::from_str(&raw).map_err(|e| {
            AlmError::Parse(format!(
                "Failed to parse ALM secrets {}: {e}",
                path.display()
            ))
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_default_result() -> Result<Self, AlmError> {
        let path = default_secrets_path()
            .ok_or_else(|| AlmError::Config("Could not determine user config directory".into()))?;
        Self::load_from_path(&path)
    }

    /// Best-effort compatibility loader for callers that cannot surface a diagnostic.
    ///
    /// New UI and command-line code should use [`Self::load_default_result`] so a malformed
    /// or unreadable secrets file is not mistaken for an empty credential store.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_default() -> Self {
        Self::load_default_result().unwrap_or_default()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_default(&self) -> Result<(), AlmError> {
        let path = default_secrets_path()
            .ok_or_else(|| AlmError::Config("Could not determine user config directory".into()))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AlmError::Io(format!("Create ALM secrets dir failed: {e}")))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| AlmError::Parse(format!("Serialize ALM secrets failed: {e}")))?;
        std::fs::write(&path, json)
            .map_err(|e| AlmError::Io(format!("Write ALM secrets failed: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| AlmError::Io(format!("Secure ALM secrets permissions failed: {e}")))?;
        }
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn env_non_empty(var: &str) -> Option<String> {
    std::env::var(var)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(target_arch = "wasm32")]
fn env_non_empty(_var: &str) -> Option<String> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn default_secrets_path() -> Option<std::path::PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let t = xdg.trim();
        if !t.is_empty() {
            return Some(
                std::path::PathBuf::from(t)
                    .join("syssur")
                    .join("alm-secrets.json"),
            );
        }
    }
    let home = std::env::var("HOME").ok()?;
    let t = home.trim();
    if t.is_empty() {
        return None;
    }
    Some(
        std::path::PathBuf::from(t)
            .join(".config")
            .join("syssur")
            .join("alm-secrets.json"),
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("alm-config-tests")
            .join(name)
            .join("alm-secrets.json")
    }

    #[test]
    fn secret_store_reports_malformed_json_instead_of_returning_empty_store() {
        let path = test_path("malformed");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create test dir");
        std::fs::write(&path, "{ definitely not json").expect("write malformed config");

        let err = AlmSecretStore::load_from_path(&path).expect_err("malformed JSON must fail");
        assert!(matches!(err, AlmError::Parse(_)));
        assert!(err.to_string().contains("alm-config-tests"));

        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn secret_store_treats_only_missing_file_as_default() {
        let path = test_path("missing");
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
        assert_eq!(
            AlmSecretStore::load_from_path(&path).expect("missing file is valid"),
            AlmSecretStore::default()
        );
    }
}
