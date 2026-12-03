//! Workspace integration for `sysmlv2-lint` and undoable Quick Fix application.

use std::collections::BTreeMap;
use syssur_model::{DiagnosticFix, DiagnosticItem, DiagnosticSeverity, DiagnosticTextEdit, Span};
use sysmlv2_lint::{Config, Fix, Severity, RULES};
use sysmlv2_model::json::ResolvedModel;

/// Options controlling `sysmlv2-lint` execution during workspace parsing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LintOptions {
    pub enabled: bool,
    pub config_json: Option<String>,
}

impl Default for LintOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            config_json: None,
        }
    }
}

/// Summary metadata for a built-in `sysmlv2-lint` rule, surfaced in Settings UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LintRuleSummary {
    pub id: &'static str,
    pub description: &'static str,
    pub default_severity: &'static str,
}

/// Lists all built-in `sysmlv2-lint` rules and their default severities.
pub fn available_lint_rules() -> Vec<LintRuleSummary> {
    RULES
        .iter()
        .map(|r| LintRuleSummary {
            id: r.id.id(),
            description: r.description,
            default_severity: r.default.as_str(),
        })
        .collect()
}

fn map_lint_severity(sev: Severity) -> Option<DiagnosticSeverity> {
    match sev {
        Severity::Off => None,
        Severity::Hint => Some(DiagnosticSeverity::Hint),
        Severity::Info => Some(DiagnosticSeverity::Info),
        Severity::Warn => Some(DiagnosticSeverity::Warning),
        Severity::Error => Some(DiagnosticSeverity::Error),
    }
}

fn convert_fix(fix: Fix, unit_files: &[String]) -> Option<DiagnosticFix> {
    let mut edits = Vec::with_capacity(fix.edits.len());
    for e in fix.edits {
        let file = unit_files.get(e.unit)?.clone();
        if file.is_empty() {
            return None;
        }
        edits.push(DiagnosticTextEdit {
            file,
            start: e.span.start as usize,
            end: e.span.end as usize,
            replacement: e.replacement,
        });
    }
    if edits.is_empty() {
        return None;
    }
    Some(DiagnosticFix {
        label: fix.label,
        deletes: fix.deletes,
        semantic: fix.semantic,
        edits,
    })
}

/// Runs `sysmlv2-lint` across user workspace units on the already-built `ResolvedModel`.
pub fn run_workspace_lint(
    resolved: &mut ResolvedModel,
    unit_files: &[String],
    user_units: &[(usize, &str, &str)],
    opts: &LintOptions,
) -> Vec<DiagnosticItem> {
    if !opts.enabled || user_units.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let config = match opts
        .config_json
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match Config::from_json(raw) {
            Ok(cfg) => cfg,
            Err(err) => {
                out.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Warning,
                    message: format!("Invalid lint config JSON ({err}); using defaults"),
                    span: Span::new("<lint-config>", 0, 0),
                    rule: Some("lint-config".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
                Config::default()
            }
        },
        None => Config::default(),
    };

    for finding in sysmlv2_lint::lint_units(resolved, &config, user_units) {
        let Some(severity) = map_lint_severity(finding.severity) else {
            continue;
        };
        let file = finding
            .unit
            .and_then(|u| unit_files.get(u))
            .filter(|f| !f.is_empty())
            .cloned()
            .unwrap_or_else(|| "<workspace>".to_string());
        let (start, end) = finding
            .span
            .map(|s| (s.start as usize, s.end as usize))
            .unwrap_or((0, 0));

        let fixes = finding
            .fix
            .into_iter()
            .chain(finding.alternatives)
            .filter_map(|f| convert_fix(f, unit_files))
            .collect();

        out.push(DiagnosticItem {
            severity,
            message: finding.message,
            span: Span::new(file, start, end),
            rule: Some(finding.rule.id().to_string()),
            is_lint: true,
            fixes,
        });
    }

    out
}

/// Applies a `DiagnosticFix` safely across workspace file buffers, returning modified `(file, new_text)` pairs.
pub fn apply_diagnostic_fix(
    files: &BTreeMap<String, String>,
    fix: &DiagnosticFix,
) -> BTreeMap<String, String> {
    let mut edits_by_file: BTreeMap<&str, Vec<&DiagnosticTextEdit>> = BTreeMap::new();
    for edit in &fix.edits {
        edits_by_file
            .entry(edit.file.as_str())
            .or_default()
            .push(edit);
    }

    let mut updated = BTreeMap::new();
    for (file, mut edits) in edits_by_file {
        let Some(orig) = files.get(file) else {
            continue;
        };
        // Sort descending by start offset so earlier offsets stay valid; break ties by end descending.
        edits.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));

        let mut buf = orig.clone();
        let mut prev_start = usize::MAX;
        let mut touched = false;
        for e in edits {
            if e.start <= e.end
                && e.end <= prev_start
                && e.end <= buf.len()
                && buf.is_char_boundary(e.start)
                && buf.is_char_boundary(e.end)
            {
                buf.replace_range(e.start..e.end, &e.replacement);
                prev_start = e.start;
                touched = true;
            }
        }
        if touched && &buf != orig {
            updated.insert(file.to_string(), buf);
        }
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SysmlEngine;

    #[test]
    fn emits_lint_findings_with_rule_ids_and_fixes_and_can_disable() {
        let mut files = BTreeMap::new();
        files.insert(
            "demo.sysml".to_string(),
            "package demoPkg {\n    import ScalarValues::*;\n    part def bad_name;\n}\n"
                .to_string(),
        );

        let with_lint = SysmlEngine::parse_workspace_with_options(
            &files,
            &BTreeMap::new(),
            &LintOptions {
                enabled: true,
                config_json: None,
            },
        );
        let lints: Vec<&DiagnosticItem> = with_lint
            .graph
            .diagnostics
            .iter()
            .filter(|d| d.is_lint)
            .collect();
        assert!(!lints.is_empty(), "expected sysmlv2-lint findings");
        assert!(
            lints.iter().any(|d| d.rule.is_some()),
            "expected rule ids on lint findings: {lints:?}"
        );

        let fixable = lints
            .iter()
            .find(|d| !d.fixes.is_empty())
            .expect("expected at least one Quick Fix from import-visibility or naming-convention");
        let patched = apply_diagnostic_fix(&files, &fixable.fixes[0]);
        assert!(
            !patched.is_empty(),
            "applying diagnostic fix should modify file buffer"
        );

        let without_lint = SysmlEngine::parse_workspace_with_options(
            &files,
            &BTreeMap::new(),
            &LintOptions {
                enabled: false,
                config_json: None,
            },
        );
        assert!(
            without_lint
                .graph
                .diagnostics
                .iter()
                .all(|d| !d.is_lint),
            "linter disabled should emit zero lint findings"
        );
    }

    #[test]
    fn available_rules_inventory_is_populated() {
        let rules = available_lint_rules();
        assert!(rules.len() >= 10);
        assert!(rules.iter().any(|r| r.id == "naming-convention"));
        assert!(rules.iter().any(|r| r.id == "import-visibility"));
    }
}
