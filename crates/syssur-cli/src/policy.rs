use clap::ValueEnum;
use syssur_cmd::SyssurCommand;
use syssur_model::DefinitionGraph;

pub use syssur_lang::visibility::{file_read_visibility, package_for_element_id, packages_in_file};
pub use syssur_model::policy::{
    AccessPolicy, LocalPolicy, PackageVisibility, PolicyFileSpec, Role, WriteScope,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliRole {
    Viewer,
    Verifier,
    #[default]
    Editor,
    Admin,
}

impl From<CliRole> for Role {
    fn from(value: CliRole) -> Self {
        match value {
            CliRole::Viewer => Self::Viewer,
            CliRole::Verifier => Self::Verifier,
            CliRole::Editor => Self::Editor,
            CliRole::Admin => Self::Admin,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliPackageVisibility {
    #[default]
    WhiteBox,
    BlackBox,
    Deny,
}

impl From<CliPackageVisibility> for PackageVisibility {
    fn from(value: CliPackageVisibility) -> Self {
        match value {
            CliPackageVisibility::WhiteBox => Self::WhiteBox,
            CliPackageVisibility::BlackBox => Self::BlackBox,
            CliPackageVisibility::Deny => Self::Deny,
        }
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
