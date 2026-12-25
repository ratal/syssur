//! Pure-Rust, WASM-compatible SysML v1 -> SysML v2 importer and converter
//! implementing OMG SysML v2.1 Part 2b mappings across OMG XMI 2.5.1 (`.xmi`),
//! Eclipse Papyrus (`.uml`), Cameo/MagicDraw (`.mdzip`/`.xml`), and
//! Enterprise Architect XMI.

mod behavior_emit;
pub mod contract;
pub mod diagrams;
pub mod evaluator;
pub mod foundations;
pub mod library;
pub mod loader;
pub mod mapping;
pub mod report;
pub mod runtime;
pub mod transform;
pub mod v1_ir;
mod views_emit;
pub mod workspace;

#[cfg(test)]
mod tests;

pub use evaluator::{
    transform_v1_to_canonical, ContractTransformationResult, RuleEvidence, TransformationEvidence,
};
pub use mapping::{
    mapping_subset_manifest, MappingRule, MappingSubsetManifest, MappingSupportLevel,
};
pub use report::{
    MigrationEntry, MigrationReport, MigrationSummary, MigrationVerdict, ReportDiagnostic,
};
pub use workspace::{plan_workspace_merge, CollisionItem, WorkspaceMergePlan};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use thiserror::Error;

/// Errors raised while decoding or transforming a SysML v1 input model.
#[derive(Debug, Error)]
pub enum MigrateError {
    #[error("Empty SysML v1 input `{0}`")]
    EmptyInput(String),
    #[error("Failed to read archive `{filename}`: {message}")]
    ArchiveError { filename: String, message: String },
    #[error("Invalid XML/XMI in `{filename}`: {message}")]
    XmlError { filename: String, message: String },
    #[error("Input `{filename}` is not valid UTF-8 XML/XMI: {message}")]
    Utf8Error { filename: String, message: String },
    #[error(
        "Source model `{filename}` has {issue_count} UML4SysML validation issue(s): {first_issue}"
    )]
    SourceValidationError {
        filename: String,
        issue_count: usize,
        first_issue: String,
    },
    #[error("Invalid Papyrus notation document: {message}")]
    NotationError { message: String },
    #[error("No UML/SysML model elements found in `{0}`")]
    NoModelFound(String),
    #[error(
        "Strict migration failed with {unmapped} unmapped element(s) and {errors} validation error(s); approximated, partial, and nonnormative mappings are also rejected"
    )]
    StrictFailure { unmapped: usize, errors: usize },
}

/// Authoring tool / serialization dialect of the incoming SysML v1 model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceDialect {
    #[default]
    Auto,
    OmgXmi,
    Papyrus,
    Cameo,
    EnterpriseArchitect,
}

impl SourceDialect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::OmgXmi => "omg-xmi",
            Self::Papyrus => "papyrus",
            Self::Cameo => "cameo",
            Self::EnterpriseArchitect => "ea",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto-detect",
            Self::OmgXmi => "OMG XMI 2.5.1 (.xmi)",
            Self::Papyrus => "Eclipse Papyrus (.uml)",
            Self::Cameo => "Cameo / MagicDraw (.mdzip/.xml)",
            Self::EnterpriseArchitect => "Enterprise Architect XMI",
        }
    }
}

impl fmt::Display for SourceDialect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Target workspace integration mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImportMode {
    /// Generate a standalone new Syssur workspace/project.
    #[default]
    NewWorkspace,
    /// Import migrated packages into an existing workspace with collision resolution.
    ExtendWorkspace,
}

/// How package or filename collisions are handled in [`ImportMode::ExtendWorkspace`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CollisionStrategy {
    /// Rename colliding `.sysml` file and top-level package (`_2`, `_3`, ...).
    #[default]
    Rename,
    /// Append migrated definitions into the colliding existing file/package.
    Merge,
    /// Skip files/packages that collide with existing workspace files.
    Skip,
}

fn default_true() -> bool {
    true
}

/// Configuration options controlling SysML v1 -> v2 migration & validation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrateOptions {
    pub dialect: SourceDialect,
    /// Emit a single combined `.sysml` file rather than splitting per top-level package.
    pub single_file: bool,
    /// Emit ambient `@MigrationSource { xmiId = "..."; ... }` annotations inside migrated elements.
    pub trace_ids: bool,
    /// Fail on unmapped, approximated, partial/nonnormative, or validation-error outcomes.
    pub strict: bool,
    /// Skip standard UML/SysML libraries and tool customization profiles cleanly.
    pub skip_tool_profiles: bool,
    /// Validate generated `.sysml` files with `syssur-lang` against the embedded OMG 2026-10 stdlib.
    pub validate: bool,
    /// Migrate extracted SysML v1 diagrams (Cameo/Papyrus/EA) into SysML v2 `view` blocks (`views.sysml`).
    #[serde(default = "default_true")]
    pub include_diagrams: bool,
    /// Emit exact absolute `@DiagramLayout` (`v2`) coordinates inside migrated `view` blocks.
    #[serde(default = "default_true")]
    pub include_layouts: bool,
    /// Optional override name for the root package.
    pub root_package_override: Option<String>,
}

impl Default for MigrateOptions {
    fn default() -> Self {
        Self {
            dialect: SourceDialect::Auto,
            single_file: false,
            trace_ids: false,
            strict: false,
            skip_tool_profiles: true,
            validate: true,
            include_diagrams: true,
            include_layouts: true,
            root_package_override: None,
        }
    }
}

/// Output of a SysML v1 -> v2 migration run.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MigrationResult {
    pub detected_dialect: SourceDialect,
    pub files: BTreeMap<String, String>,
    pub report: MigrationReport,
    pub validation_diagnostics: Vec<syssur_model::DiagnosticItem>,
}

/// Migrates raw bytes from `.xmi`, `.uml`, `.xml`, `.zip`, or `.mdzip` into validated SysML v2 files.
pub fn migrate_bytes(
    filename: &str,
    bytes: &[u8],
    options: &MigrateOptions,
) -> Result<MigrationResult, MigrateError> {
    migrate_bytes_with_notation(filename, bytes, None, options)
}

/// Migrates raw bytes alongside an optional external Papyrus `.notation` XML payload.
pub fn migrate_bytes_with_notation(
    filename: &str,
    bytes: &[u8],
    notation_xml: Option<&str>,
    options: &MigrateOptions,
) -> Result<MigrationResult, MigrateError> {
    if bytes.is_empty() {
        return Err(MigrateError::EmptyInput(filename.to_string()));
    }
    let v1 = loader::load_v1_bytes_with_notation(filename, bytes, notation_xml, options)?;
    finalize_migration(v1, options)
}

/// Migrates UTF-8 XML/XMI text directly into validated SysML v2 files.
pub fn migrate_xml(
    filename: &str,
    xml: &str,
    options: &MigrateOptions,
) -> Result<MigrationResult, MigrateError> {
    migrate_xml_with_notation(filename, xml, None, options)
}

/// Migrates UTF-8 XML/XMI text alongside an optional Papyrus `.notation` XML document.
pub fn migrate_xml_with_notation(
    filename: &str,
    xml: &str,
    notation_xml: Option<&str>,
    options: &MigrateOptions,
) -> Result<MigrationResult, MigrateError> {
    if xml.trim().is_empty() {
        return Err(MigrateError::EmptyInput(filename.to_string()));
    }
    let v1 = loader::load_v1_xml_with_notation(filename, xml, notation_xml, options, false)?;
    finalize_migration(v1, options)
}

fn finalize_migration(
    v1: v1_ir::V1Model,
    options: &MigrateOptions,
) -> Result<MigrationResult, MigrateError> {
    let result = transform::transform_model(&v1, options);
    if options.strict && !result.report.is_strict_acceptable() {
        return Err(MigrateError::StrictFailure {
            unmapped: result.report.summary.unmapped,
            errors: result.report.summary.validation_errors,
        });
    }
    Ok(result)
}
