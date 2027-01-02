//! Portable RBAC roles, package visibility levels (`WhiteBox`, `BlackBox`, `Deny`),
//! and project-scoped policy documents shared across `syssur-model`, `syssur-lang`,
//! `syssur-auth`, `syssur-server`, `syssur-cli`, and `syssur-app` (Native & WASM).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use thiserror::Error;

/// A classified write-policy denial.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum PolicyDenied {
    /// The Viewer role cannot mutate a model.
    #[error("Permission denied: 'viewer' role cannot modify the model")]
    ViewerWrite,
    /// The Verifier role may only change verification/requirement traceability.
    #[error("Permission denied: 'verifier' role can only modify satisfy/verify/requirement links")]
    VerifierScope,
    /// A package is explicitly hidden.
    #[error("Permission denied: package '{package}' is denied by policy")]
    PackageDenied {
        /// Canonical package identifier.
        package: String,
    },
    /// A package is read-only for this role.
    #[error("Permission denied: package '{package}' is black-box (read-only interface)")]
    PackageBlackBox {
        /// Canonical package identifier.
        package: String,
    },
}

/// A classified local/project policy loading error.
#[derive(Debug, Error)]
pub enum PolicyFileError {
    /// The policy file could not be read.
    #[error("Failed to read policy file {path}: {source}")]
    Read {
        /// User-supplied file path.
        path: String,
        /// Filesystem failure.
        #[source]
        source: std::io::Error,
    },
    /// JSON is malformed before a full/legacy shape can be selected.
    #[error("invalid policy JSON: {0}")]
    InvalidJson(#[source] serde_json::Error),
    /// A legacy CLI policy file contained malformed JSON.
    #[error("Invalid policy JSON {path}: {source}")]
    InvalidCliJson {
        /// Policy file path supplied by the caller.
        path: String,
        /// JSON decoder failure.
        #[source]
        source: serde_json::Error,
    },
    /// JSON failed to decode as a project policy document.
    #[error("invalid project policy JSON: {0}")]
    InvalidProjectPolicy(#[source] serde_json::Error),
    /// JSON failed to decode as the legacy policy-file shape.
    #[error("invalid policy spec JSON: {0}")]
    InvalidPolicySpec(#[source] serde_json::Error),
}

impl From<PolicyDenied> for String {
    fn from(error: PolicyDenied) -> Self {
        error.to_string()
    }
}

impl From<PolicyFileError> for String {
    fn from(error: PolicyFileError) -> Self {
        error.to_string()
    }
}

/// RBAC role ordered from least privileged (`Viewer`) to most privileged (`Admin`).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Viewer,
    Verifier,
    #[default]
    Editor,
    Admin,
}

impl Role {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Verifier => "verifier",
            Self::Editor => "editor",
            Self::Admin => "admin",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Viewer => "Viewer",
            Self::Verifier => "Verifier",
            Self::Editor => "Editor",
            Self::Admin => "Admin",
        }
    }

    pub fn parse_loose(raw: &str) -> Option<Self> {
        let s = raw.trim().to_ascii_lowercase();
        let tail = s
            .rsplit_once(':')
            .map(|(_, r)| r)
            .or_else(|| s.rsplit_once('/').map(|(_, r)| r))
            .unwrap_or(s.as_str());
        match tail {
            "viewer" | "read" | "reader" | "readonly" | "read-only" | "guest" | "reporter" => {
                Some(Self::Viewer)
            }
            "verifier" | "qa" | "triage" | "auditor" | "validator" => Some(Self::Verifier),
            "editor" | "write" | "writer" | "developer" | "engineer" | "maintainer" => {
                Some(Self::Editor)
            }
            "admin" | "administrator" | "owner" | "superadmin" => Some(Self::Admin),
            _ => None,
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Role {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "viewer" => Ok(Self::Viewer),
            "verifier" => Ok(Self::Verifier),
            "editor" => Ok(Self::Editor),
            "admin" => Ok(Self::Admin),
            other => Err(format!(
                "invalid role '{other}' (expected viewer, verifier, editor, or admin)"
            )),
        }
    }
}

/// Package-level visibility controlling intellectual property (IP) exposure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackageVisibility {
    #[default]
    WhiteBox,
    BlackBox,
    Deny,
}

impl PackageVisibility {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WhiteBox => "white-box",
            Self::BlackBox => "black-box",
            Self::Deny => "deny",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::WhiteBox => "White-Box",
            Self::BlackBox => "Black-Box",
            Self::Deny => "Deny",
        }
    }
}

impl fmt::Display for PackageVisibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PackageVisibility {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "white-box" | "whitebox" | "white_box" => Ok(Self::WhiteBox),
            "black-box" | "blackbox" | "black_box" => Ok(Self::BlackBox),
            "deny" | "hidden" | "none" => Ok(Self::Deny),
            other => Err(format!(
                "invalid visibility '{other}' (expected white-box, black-box, or deny)"
            )),
        }
    }
}

/// Mutation scope used to distinguish general architecture edits from V&V-only edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteScope {
    General,
    VerificationOnly,
}

/// Effective access policy evaluated for a single user/session on a workspace or project.
pub trait AccessPolicy: Send + Sync {
    fn role(&self) -> Role;
    fn package_visibility(&self, package_id: &str) -> PackageVisibility;

    /// Whether package visibility can be safely treated as unrestricted for write checks.
    ///
    /// Implementations should keep the conservative default unless both their default
    /// and every override always evaluate to [`PackageVisibility::WhiteBox`].
    fn has_unrestricted_package_writes(&self) -> bool {
        false
    }

    fn can_read_package(&self, package_id: &str) -> bool {
        self.package_visibility(package_id) != PackageVisibility::Deny
    }

    fn is_black_box(&self, package_id: &str) -> bool {
        self.package_visibility(package_id) == PackageVisibility::BlackBox
    }

    /// Checks a write while retaining the legacy string error surface.
    fn can_write(&self, package_id: Option<&str>, scope: WriteScope) -> Result<(), String> {
        self.can_write_typed(package_id, scope)
            .map_err(PolicyDenied::into)
    }

    /// Checks a write and returns a machine-classifiable denial.
    fn can_write_typed(
        &self,
        package_id: Option<&str>,
        scope: WriteScope,
    ) -> Result<(), PolicyDenied> {
        match self.role() {
            Role::Viewer => return Err(PolicyDenied::ViewerWrite),
            Role::Verifier if scope != WriteScope::VerificationOnly => {
                return Err(PolicyDenied::VerifierScope);
            }
            _ => {}
        }
        if let Some(pkg) = package_id {
            match self.package_visibility(pkg) {
                PackageVisibility::Deny => {
                    return Err(PolicyDenied::PackageDenied {
                        package: pkg.to_string(),
                    });
                }
                PackageVisibility::BlackBox if self.role() != Role::Admin => {
                    return Err(PolicyDenied::PackageBlackBox {
                        package: pkg.to_string(),
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Single-subject JSON policy specification (`--policy` / `SYSSUR_POLICY_FILE`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyFileSpec {
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub default_visibility: PackageVisibility,
    #[serde(default)]
    pub packages: BTreeMap<String, PackageVisibility>,
}

/// Resolved concrete policy for a single user/session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalPolicy {
    pub role: Role,
    pub default_visibility: PackageVisibility,
    pub package_rules: BTreeMap<String, PackageVisibility>,
}

impl Default for LocalPolicy {
    fn default() -> Self {
        Self {
            role: Role::Editor,
            default_visibility: PackageVisibility::WhiteBox,
            package_rules: BTreeMap::new(),
        }
    }
}

impl LocalPolicy {
    pub fn new(role: Role, default_visibility: PackageVisibility) -> Self {
        Self {
            role,
            default_visibility,
            package_rules: BTreeMap::new(),
        }
    }

    pub fn from_spec(spec: PolicyFileSpec) -> Self {
        Self {
            role: spec.role,
            default_visibility: spec.default_visibility,
            package_rules: spec.packages,
        }
    }

    pub fn to_spec(&self) -> PolicyFileSpec {
        PolicyFileSpec {
            role: self.role,
            default_visibility: self.default_visibility,
            packages: self.package_rules.clone(),
        }
    }

    pub fn with_package_rule(mut self, pkg: impl Into<String>, vis: PackageVisibility) -> Self {
        self.package_rules.insert(pkg.into(), vis);
        self
    }

    /// Loads a policy from legacy CLI options, preserving the original string error surface.
    pub fn from_cli(
        role: Option<Role>,
        policy_file: Option<&std::path::Path>,
        allow_pkgs: &[String],
        black_box_pkgs: &[String],
        deny_pkgs: &[String],
    ) -> Result<Self, String> {
        Self::from_cli_typed(role, policy_file, allow_pkgs, black_box_pkgs, deny_pkgs)
            .map_err(PolicyFileError::into)
    }

    /// Loads a policy from CLI options with classifiable file/JSON errors.
    pub fn from_cli_typed(
        role: Option<Role>,
        policy_file: Option<&std::path::Path>,
        allow_pkgs: &[String],
        black_box_pkgs: &[String],
        deny_pkgs: &[String],
    ) -> Result<Self, PolicyFileError> {
        let mut policy = if let Some(path) = policy_file {
            let raw = std::fs::read_to_string(path).map_err(|source| PolicyFileError::Read {
                path: path.display().to_string(),
                source,
            })?;
            let spec: PolicyFileSpec =
                serde_json::from_str(&raw).map_err(|source| PolicyFileError::InvalidCliJson {
                    path: path.display().to_string(),
                    source,
                })?;
            Self::from_spec(spec)
        } else {
            Self::default()
        };

        if let Some(r) = role {
            policy.role = r;
        }
        for p in allow_pkgs {
            policy
                .package_rules
                .insert(p.clone(), PackageVisibility::WhiteBox);
        }
        for p in black_box_pkgs {
            policy
                .package_rules
                .insert(p.clone(), PackageVisibility::BlackBox);
        }
        for p in deny_pkgs {
            policy
                .package_rules
                .insert(p.clone(), PackageVisibility::Deny);
        }
        Ok(policy)
    }

    /// Converts package rules to stringified wire map for `SyncMessage::PolicyInfo`.
    pub fn wire_package_map(&self) -> BTreeMap<String, String> {
        self.package_rules
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().to_string()))
            .collect()
    }
}

impl AccessPolicy for LocalPolicy {
    fn role(&self) -> Role {
        self.role
    }

    fn package_visibility(&self, package_id: &str) -> PackageVisibility {
        if let Some(&vis) = self.package_rules.get(package_id) {
            return vis;
        }
        let mut best: Option<(usize, PackageVisibility)> = None;
        for (rule_pkg, &vis) in &self.package_rules {
            if let Some(rest) = package_id.strip_prefix(rule_pkg.as_str()) {
                if rest.is_empty() || rest.starts_with("::") {
                    let score = rule_pkg.len();
                    if best.is_none_or(|(best_len, _)| score > best_len) {
                        best = Some((score, vis));
                    }
                }
            }
        }
        best.map(|(_, v)| v).unwrap_or(self.default_visibility)
    }

    fn has_unrestricted_package_writes(&self) -> bool {
        self.default_visibility == PackageVisibility::WhiteBox
            && self
                .package_rules
                .values()
                .all(|visibility| *visibility == PackageVisibility::WhiteBox)
    }
}

/// Matcher targeting a specific user, username, email, OIDC group, or OIDC role
/// inside a project's persisted [`ProjectPolicyDocument`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubjectPolicyRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oidc_role: Option<String>,
    pub role: Role,
    #[serde(default)]
    pub default_visibility: PackageVisibility,
    #[serde(default)]
    pub packages: BTreeMap<String, PackageVisibility>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl SubjectPolicyRule {
    /// Returns true if this rule targets an individual user (higher precedence than group/role rules).
    pub fn is_direct_user_rule(&self) -> bool {
        self.subject.is_some() || self.username.is_some() || self.email.is_some()
    }
}

/// Project-scoped governance policy document persisted in `ProjectStore` (`project_policies`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPolicyDocument {
    #[serde(default)]
    pub project_id: String,
    #[serde(default = "default_viewer_role")]
    pub default_role: Role,
    #[serde(default)]
    pub default_visibility: PackageVisibility,
    #[serde(default)]
    pub default_packages: BTreeMap<String, PackageVisibility>,
    #[serde(default)]
    pub rules: Vec<SubjectPolicyRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<String>,
    #[serde(default)]
    pub updated_at_unix: u64,
}

fn default_viewer_role() -> Role {
    Role::Viewer
}

impl Default for ProjectPolicyDocument {
    fn default() -> Self {
        Self {
            project_id: String::new(),
            default_role: Role::Viewer,
            default_visibility: PackageVisibility::WhiteBox,
            default_packages: BTreeMap::new(),
            rules: Vec::new(),
            updated_by: None,
            updated_at_unix: 0,
        }
    }
}

impl ProjectPolicyDocument {
    /// Parses either a full [`ProjectPolicyDocument`] or a legacy [`PolicyFileSpec`] JSON file.
    /// Parses either policy shape while preserving the original string error surface.
    pub fn from_json_or_legacy(raw: &str) -> Result<Self, String> {
        Self::from_json_or_legacy_typed(raw).map_err(PolicyFileError::into)
    }

    /// Parses either policy shape with classifiable JSON/shape errors.
    pub fn from_json_or_legacy_typed(raw: &str) -> Result<Self, PolicyFileError> {
        let val: serde_json::Value =
            serde_json::from_str(raw).map_err(PolicyFileError::InvalidJson)?;
        if val.get("rules").is_some() || val.get("default_role").is_some() {
            serde_json::from_value(val).map_err(PolicyFileError::InvalidProjectPolicy)
        } else {
            let spec: PolicyFileSpec =
                serde_json::from_value(val).map_err(PolicyFileError::InvalidPolicySpec)?;
            Ok(Self {
                project_id: String::new(),
                default_role: spec.role,
                default_visibility: spec.default_visibility,
                default_packages: spec.packages,
                rules: Vec::new(),
                updated_by: None,
                updated_at_unix: 0,
            })
        }
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;

    #[test]
    fn write_denials_keep_stable_messages_and_categories() {
        let policy = LocalPolicy {
            role: Role::Viewer,
            ..LocalPolicy::default()
        };
        assert_eq!(
            policy.can_write_typed(None, WriteScope::General),
            Err(PolicyDenied::ViewerWrite)
        );
        assert_eq!(
            policy.can_write(None, WriteScope::General).unwrap_err(),
            "Permission denied: 'viewer' role cannot modify the model"
        );

        let verifier = LocalPolicy {
            role: Role::Verifier,
            ..LocalPolicy::default()
        };
        assert_eq!(
            verifier.can_write_typed(None, WriteScope::General),
            Err(PolicyDenied::VerifierScope)
        );

        let legacy: Result<(), String> = verifier.can_write(None, WriteScope::General);
        assert!(legacy.is_err());
        let legacy_file: Result<LocalPolicy, String> =
            LocalPolicy::from_cli(None, None, &[], &[], &[]);
        assert!(legacy_file.is_ok());
    }

    #[test]
    fn policy_document_decode_reports_the_failed_shape() {
        let error = ProjectPolicyDocument::from_json_or_legacy_typed("{").unwrap_err();
        assert!(matches!(error, PolicyFileError::InvalidJson(_)));

        let error = ProjectPolicyDocument::from_json_or_legacy_typed(
            r#"{"default_role":"editor","rules":"not-an-array"}"#,
        )
        .unwrap_err();
        assert!(matches!(error, PolicyFileError::InvalidProjectPolicy(_)));

        let error = ProjectPolicyDocument::from_json_or_legacy_typed(
            r#"{"role":42,"default_visibility":"white-box"}"#,
        )
        .unwrap_err();
        assert!(matches!(error, PolicyFileError::InvalidPolicySpec(_)));
    }
}
