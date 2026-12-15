use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use syssur_cmd::SyssurCommand;
use syssur_model::DefinitionGraph;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Viewer,
    Verifier,
    #[default]
    Editor,
    Admin,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum PackageVisibility {
    #[default]
    WhiteBox,
    BlackBox,
    Deny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteScope {
    General,
    VerificationOnly,
}

pub trait AccessPolicy: Send + Sync {
    fn role(&self) -> Role;
    fn package_visibility(&self, package_id: &str) -> PackageVisibility;

    fn can_read_package(&self, package_id: &str) -> bool {
        self.package_visibility(package_id) != PackageVisibility::Deny
    }

    fn is_black_box(&self, package_id: &str) -> bool {
        self.package_visibility(package_id) == PackageVisibility::BlackBox
    }

    fn can_write(&self, package_id: Option<&str>, scope: WriteScope) -> Result<(), String> {
        match self.role() {
            Role::Viewer => {
                return Err("Permission denied: 'viewer' role cannot modify the model".to_string());
            }
            Role::Verifier if scope != WriteScope::VerificationOnly => {
                return Err(
                    "Permission denied: 'verifier' role can only modify satisfy/verify/requirement links"
                        .to_string(),
                );
            }
            _ => {}
        }
        if let Some(pkg) = package_id {
            match self.package_visibility(pkg) {
                PackageVisibility::Deny => {
                    return Err(format!(
                        "Permission denied: package '{pkg}' is denied by policy"
                    ));
                }
                PackageVisibility::BlackBox if self.role() != Role::Admin => {
                    return Err(format!(
                        "Permission denied: package '{pkg}' is black-box (read-only interface)"
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PolicyFileSpec {
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub default_visibility: PackageVisibility,
    #[serde(default)]
    pub packages: BTreeMap<String, PackageVisibility>,
}

#[derive(Clone, Debug)]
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

    pub fn from_cli(
        role: Option<Role>,
        policy_file: Option<&Path>,
        allow_pkgs: &[String],
        black_box_pkgs: &[String],
        deny_pkgs: &[String],
    ) -> Result<Self, String> {
        let mut policy = if let Some(path) = policy_file {
            let raw = std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read policy file {}: {e}", path.display()))?;
            let spec: PolicyFileSpec = serde_json::from_str(&raw)
                .map_err(|e| format!("Invalid policy JSON {}: {e}", path.display()))?;
            Self {
                role: spec.role,
                default_visibility: spec.default_visibility,
                package_rules: spec.packages,
            }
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

    pub fn with_package_rule(mut self, pkg: impl Into<String>, vis: PackageVisibility) -> Self {
        self.package_rules.insert(pkg.into(), vis);
        self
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
}

/// Returns true if a command is scoped purely to verification / requirement traceability.
pub fn is_verification_command(cmd: &SyssurCommand) -> bool {
    match cmd {
        SyssurCommand::LinkSatisfy { .. }
        | SyssurCommand::CreateRequirement { .. }
        | SyssurCommand::AddViewSatisfyViewpoint { .. }
        | SyssurCommand::RemoveViewSatisfyViewpoint { .. } => true,
        SyssurCommand::CreateRelationship { kind, .. } => {
            matches!(kind.as_str(), "satisfy" | "verify")
        }
        _ => false,
    }
}

/// Extracts the root package identifier from an element ID (`A::B::c` -> `A`).
pub fn package_for_element_id(graph: &DefinitionGraph, id_or_name: &str) -> Option<String> {
    if graph.packages.keys().any(|p| p.as_str() == id_or_name) {
        return Some(id_or_name.to_string());
    }
    if let Some((head, _)) = id_or_name.split_once("::") {
        // Prefer deepest known package prefix.
        let mut cur = id_or_name;
        while let Some((prefix, _)) = cur.rsplit_once("::") {
            if graph.packages.keys().any(|p| p.as_str() == prefix) {
                return Some(prefix.to_string());
            }
            cur = prefix;
        }
        return Some(head.to_string());
    }
    None
}

/// Lists packages declared inside a specific workspace file.
pub fn packages_in_file(graph: &DefinitionGraph, file: &str) -> Vec<String> {
    graph
        .packages
        .values()
        .filter(|p| p.span.file == file)
        .map(|p| p.id.as_str().to_string())
        .collect()
}

/// Infers the target package for a `SyssurCommand` using explicit fields or `DefinitionGraph`.
pub fn infer_target_package_for_command(
    cmd: &SyssurCommand,
    graph: &DefinitionGraph,
) -> Option<String> {
    match cmd {
        SyssurCommand::CreatePackage { name, .. }
        | SyssurCommand::AddPackageImport {
            package_name: name, ..
        }
        | SyssurCommand::CreateView { package: name, .. }
        | SyssurCommand::CreatePartDef { package: name, .. }
        | SyssurCommand::CreateRequirement { package: name, .. }
        | SyssurCommand::LinkSatisfy { package: name, .. }
        | SyssurCommand::ExtractDefinition { package: name, .. } => {
            package_for_element_id(graph, name).or_else(|| Some(name.clone()))
        }
        SyssurCommand::MoveElementToPackage { target_package, .. } => Some(target_package.clone()),
        _ => {
            let file = cmd.target_file();
            packages_in_file(graph, file).into_iter().next()
        }
    }
}

/// Checks whether the active policy permits reading raw source of `file`.
pub fn file_read_visibility(
    policy: &dyn AccessPolicy,
    graph: &DefinitionGraph,
    file: &str,
) -> Result<PackageVisibility, String> {
    let pkgs = packages_in_file(graph, file);
    if pkgs.is_empty() {
        return Ok(PackageVisibility::WhiteBox);
    }
    let mut has_black_box = false;
    let mut visible_count = 0usize;
    for p in &pkgs {
        match policy.package_visibility(p) {
            PackageVisibility::WhiteBox => visible_count += 1,
            PackageVisibility::BlackBox => {
                visible_count += 1;
                has_black_box = true;
            }
            PackageVisibility::Deny => {}
        }
    }
    if visible_count == 0 {
        return Err(format!(
            "Permission denied: all packages in '{file}' are hidden by policy"
        ));
    }
    if has_black_box || visible_count < pkgs.len() {
        Ok(PackageVisibility::BlackBox)
    } else {
        Ok(PackageVisibility::WhiteBox)
    }
}

/// Checks whether a command write on `file` and inferred package is permitted.
pub fn check_command_policy(
    policy: &dyn AccessPolicy,
    graph: &DefinitionGraph,
    cmd: &SyssurCommand,
) -> Result<(), String> {
    let scope = if is_verification_command(cmd) {
        WriteScope::VerificationOnly
    } else {
        WriteScope::General
    };
    let pkgs = packages_in_file(graph, cmd.target_file());
    if pkgs.len() > 1 {
        for p in &pkgs {
            policy.can_write(Some(p.as_str()), scope)?;
        }
        Ok(())
    } else {
        let pkg = infer_target_package_for_command(cmd, graph);
        policy.can_write(pkg.as_deref(), scope)
    }
}

/// Checks whether directly editing/creating `file` is permitted.
pub fn check_file_write_policy(
    policy: &dyn AccessPolicy,
    graph: &DefinitionGraph,
    file: &str,
) -> Result<(), String> {
    let pkgs = packages_in_file(graph, file);
    if pkgs.is_empty() {
        policy.can_write(None, WriteScope::General)
    } else {
        for p in &pkgs {
            policy.can_write(Some(p.as_str()), WriteScope::General)?;
        }
        Ok(())
    }
}
