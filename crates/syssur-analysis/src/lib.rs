//! Domain engineering analysis engines for Syssur:
//! - Expression evaluation & interval/Z3 SMT verification (`eval`)
//! - ISO 26262 Functional Safety, HARA, SMT ASIL decomposition, hybrid FMECA & FTA (`safety`, `safety_smt`, `safety_analysis`)
//! - ISO/SAE 21434 Cybersecurity TARA, attack paths & UNECE R155 compliance (`cyber`)
//! - MBPLE Variability extraction, CSP/Z3 validation & materialization (`variability`)
//! - Requirement Engineering numbering, uniqueness, glossary & formalization (`req_engineering`)
//! - Traceability Suspect Links baseline, transitive propagation & acknowledgement (`suspect`)

pub mod analytics;
mod coordinator;
pub mod csv;
pub mod cyber;
pub mod eval;
pub mod req_engineering;
pub mod safety;
pub mod safety_analysis;
pub mod safety_smt;
pub mod suspect;
pub mod variability;

#[cfg(test)]
mod tests;

pub use coordinator::{CoordinatedAnalysis, ParseAnalyzeCoordinator, WorkspaceAnalysisSnapshot};

use std::collections::{BTreeMap, BTreeSet};
use syssur_lang::{
    lint::LintOptions, LivePreviewMode, LiveWorkspaceGraphParseResult, LiveWorkspaceParseResult,
    SysmlEngine, WorkspaceParseResult,
};
use syssur_model::{DefinitionGraph, SuspectImpact};

/// Runs all domain engineering lint passes (`ISO 26262`, `ISO 21434`, `Suspect Links`,
/// `Req Engineering`) and populates `graph.suspect_elements` when `@SuspectBaseline` is present.
///
/// Deduplicates diagnostics against existing entries in `graph.diagnostics`.
pub fn enrich_workspace_diagnostics(
    graph: &mut DefinitionGraph,
    files: &BTreeMap<String, String>,
    lint_enabled: bool,
) {
    let mut seen_diags: BTreeSet<(String, usize, usize, String)> = graph
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.span.file.clone(),
                d.span.start,
                d.span.end,
                d.message.clone(),
            )
        })
        .collect();

    let mut new_diags = Vec::new();
    if lint_enabled {
        new_diags.extend(safety::run_iso26262_lint(graph));
        new_diags.extend(cyber::run_iso21434_lint(graph));
        new_diags.extend(suspect::run_suspect_lint(graph));
    }
    new_diags.extend(req_engineering::run_req_engineering_lint(
        graph,
        files,
        lint_enabled,
    ));
    for diag in new_diags {
        if seen_diags.insert((
            diag.span.file.clone(),
            diag.span.start,
            diag.span.end,
            diag.message.clone(),
        )) {
            graph.diagnostics.push(diag);
        }
    }

    if graph
        .metadata_annotations
        .iter()
        .any(|a| a.metaclass.rsplit("::").next() == Some("SuspectBaseline"))
    {
        let rep = suspect::analyze_suspect_links(graph);
        for (elem_id, status) in rep.impacted_elements {
            let impact = match status {
                suspect::SuspectStatus::DirectSuspect => SuspectImpact::Direct,
                suspect::SuspectStatus::TransitiveSuspect => SuspectImpact::Transitive,
                _ => continue,
            };
            graph.suspect_elements.insert(elem_id, impact);
        }
    }
}

/// Parses a workspace via `syssur-lang` and enriches diagnostics with all domain analysis passes.
pub fn parse_and_analyze_workspace(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    lint_opts: &LintOptions,
) -> WorkspaceParseResult {
    let mut parsed =
        SysmlEngine::parse_workspace_with_options(files, external_libraries, lint_opts);
    enrich_workspace_diagnostics(&mut parsed.graph, files, lint_opts.enabled);
    parsed
}

/// Live-preview variant that uses shadow syntax repair on incomplete buffers while keeping
/// authoritative diagnostics from the unedited source files.
pub fn parse_and_analyze_workspace_live(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    lint_opts: &LintOptions,
) -> LiveWorkspaceParseResult {
    let mut res = SysmlEngine::parse_workspace_live_preview(files, external_libraries, lint_opts);
    if res.preview_mode == LivePreviewMode::Exact {
        enrich_workspace_diagnostics(&mut res.parsed.graph, files, lint_opts.enabled);
    }
    res
}

/// Graph-only live-preview parsing for interactive consumers.
pub fn parse_and_analyze_workspace_graph_live(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    lint_opts: &LintOptions,
) -> LiveWorkspaceGraphParseResult {
    let mut res =
        SysmlEngine::parse_workspace_graph_live_preview(files, external_libraries, lint_opts);
    if res.preview_mode == LivePreviewMode::Exact {
        enrich_workspace_diagnostics(&mut res.graph, files, lint_opts.enabled);
    }
    res
}

/// Convenience wrapper for `parse_and_analyze_workspace` with default lint options and no extra libs.
pub fn parse_and_analyze(files: &BTreeMap<String, String>) -> WorkspaceParseResult {
    parse_and_analyze_workspace(files, &BTreeMap::new(), &LintOptions::default())
}
