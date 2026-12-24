use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

use crate::mapping::MappingSupportLevel;

// Formatting into String is infallible; ignored fmt results below are intentional.

/// Classification of how a single SysML v1 source element was handled during migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MigrationVerdict {
    /// Clean 1:1 or standard OMG Part 2b semantic mapping.
    Mapped,
    /// Mapped with semantic approximation, normalization, or Phase 5B stubbing.
    Approximated,
    /// Not mapped in Phase 5A (recorded with source identity and reason).
    Unmapped,
    /// Intentionally skipped (standard UML/SysML libraries or modeling tool profiles).
    Skipped,
}

impl MigrationVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mapped => "mapped",
            Self::Approximated => "approximated",
            Self::Unmapped => "unmapped",
            Self::Skipped => "skipped",
        }
    }
}

/// Per-element migration audit row tying the SysML v1 `xmi:id` to the generated SysML v2 target.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationEntry {
    pub xmi_id: String,
    pub source_name: String,
    pub source_kind: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stereotypes: Vec<String>,
    pub verdict: MigrationVerdict,
    #[serde(default = "default_mapping_rule")]
    pub mapping_rule: String,
    #[serde(default = "default_support_level")]
    pub support_level: MappingSupportLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limitations: Vec<String>,
    pub v2_target: Option<String>,
    pub target_file: Option<String>,
    pub note: String,
}

fn default_mapping_rule() -> String {
    "uml:Element.unclassified".to_string()
}

fn default_support_level() -> MappingSupportLevel {
    MappingSupportLevel::Unavailable
}

/// Aggregate counts for a migration run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationSummary {
    pub total_source_elements: usize,
    pub mapped: usize,
    pub approximated: usize,
    pub unmapped: usize,
    pub skipped: usize,
    pub files_generated: usize,
    pub validation_errors: usize,
    pub validation_warnings: usize,
}

/// Serializable diagnostic captured when validating generated `.sysml` output against `syssur-lang`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportDiagnostic {
    pub severity: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Full structured audit report emitted for every SysML v1 -> v2 migration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationReport {
    pub source_filename: String,
    pub detected_dialect: String,
    pub summary: MigrationSummary,
    pub entries: Vec<MigrationEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<ReportDiagnostic>,
}

impl MigrationReport {
    pub fn recompute_summary(&mut self, files_generated: usize) {
        self.recompute_summary_for_inventory(files_generated, self.entries.len());
    }

    /// Recomputes aggregate counts using the source inventory established by the loader.
    ///
    /// Diagram and other derived report rows are still classified, but the source
    /// element total is deliberately not inferred from report rows.
    pub fn recompute_summary_for_inventory(
        &mut self,
        files_generated: usize,
        total_source_elements: usize,
    ) {
        let mut s = MigrationSummary {
            total_source_elements,
            files_generated,
            validation_errors: self
                .diagnostics
                .iter()
                .filter(|d| d.severity == "error")
                .count(),
            validation_warnings: self
                .diagnostics
                .iter()
                .filter(|d| d.severity == "warning")
                .count(),
            ..Default::default()
        };
        for e in &self.entries {
            match e.verdict {
                MigrationVerdict::Mapped => s.mapped += 1,
                MigrationVerdict::Approximated => s.approximated += 1,
                MigrationVerdict::Unmapped => s.unmapped += 1,
                MigrationVerdict::Skipped => s.skipped += 1,
            }
        }
        self.summary = s;
    }

    /// Returns `true` when the report is internally complete and passes strict migration rules.
    pub fn is_strict_acceptable(&self) -> bool {
        let classified = self.summary.mapped
            + self.summary.approximated
            + self.summary.unmapped
            + self.summary.skipped;
        classified == self.summary.total_source_elements
            && self.summary.unmapped == 0
            && self.summary.validation_errors == 0
            && self.entries.iter().all(|entry| {
                entry.verdict == MigrationVerdict::Skipped
                    || (entry.verdict == MigrationVerdict::Mapped
                        && matches!(
                            entry.support_level,
                            MappingSupportLevel::Normative | MappingSupportLevel::Structural
                        ))
            })
    }

    /// Accepts a complete, validated migration while retaining explicit warnings for
    /// approximated or nonnormative mappings.
    pub fn is_apply_acceptable(&self) -> bool {
        let classified = self.summary.mapped
            + self.summary.approximated
            + self.summary.unmapped
            + self.summary.skipped;
        classified == self.summary.total_source_elements
            && self.summary.unmapped == 0
            && self.summary.validation_errors == 0
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# SysML v1 -> v2 Migration Report\n");
        let _ = writeln!(out, "- **Source:** `{}`", self.source_filename);
        let _ = writeln!(out, "- **Detected Dialect:** `{}`", self.detected_dialect);
        let _ = writeln!(
            out,
            "- **Generated Files:** {}",
            self.summary.files_generated
        );
        let _ = writeln!(
            out,
            "- **Elements:** {} total ({} mapped, {} approximated, {} unmapped, {} skipped)",
            self.summary.total_source_elements,
            self.summary.mapped,
            self.summary.approximated,
            self.summary.unmapped,
            self.summary.skipped
        );
        let _ = writeln!(
            out,
            "- **Validation:** {} error(s), {} warning(s)\n",
            self.summary.validation_errors, self.summary.validation_warnings
        );

        let _ = writeln!(out, "## Element Mappings\n");
        let _ = writeln!(
            out,
            "| Verdict | Support | Rule | Source Element | Kind / Stereotypes | `xmi:id` | Target Kind | SysML v2 Target | Limitations / Notes |"
        );
        let _ = writeln!(
            out,
            "| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |"
        );
        for e in &self.entries {
            let stereo = if e.stereotypes.is_empty() {
                e.source_kind.clone()
            } else {
                format!("{} «{}»", e.source_kind, e.stereotypes.join(", "))
            };
            let target = e
                .v2_target
                .as_deref()
                .map(|t| format!("`{t}`"))
                .unwrap_or_else(|| "—".to_string());
            let limitations = e
                .limitations
                .iter()
                .chain(std::iter::once(&e.note))
                .cloned()
                .collect::<Vec<_>>()
                .join(" ");
            let _ = writeln!(
                out,
                "| `{}` | `{:?}` | `{}` | `{}` | {} | `{}` | {} | {} | {} |",
                e.verdict.as_str(),
                e.support_level,
                e.mapping_rule,
                e.source_name.replace('|', "\\|"),
                stereo.replace('|', "\\|"),
                e.xmi_id.replace('|', "\\|"),
                e.target_kind.as_deref().unwrap_or("—").replace('|', "\\|"),
                target,
                limitations.replace('|', "\\|")
            );
        }

        if !self.diagnostics.is_empty() {
            let _ = writeln!(out, "\n## Post-Migration Validation Diagnostics\n");
            for d in &self.diagnostics {
                let _ = writeln!(
                    out,
                    "- `[{}]` `{}:{}:{}` — {}",
                    d.severity, d.file, d.line, d.column, d.message
                );
            }
        }
        out
    }
}
