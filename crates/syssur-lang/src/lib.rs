//! Adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax` + `sysmlv2-model`),
//! providing cross-file semantic validation, expression/constraint evaluation,
//! AST extraction into Syssur's `DefinitionGraph`, and canonical formatting.

mod ast_util;
pub mod completion;
pub mod cyber;
pub mod eval;
mod extract;
pub mod highlight;
pub mod interchange;
pub mod lint;
pub mod rdf;
pub mod req_engineering;
mod resolve;
pub mod safety;
pub mod safety_analysis;
pub mod safety_smt;
pub mod stdlib_catalog;
pub mod suspect;
pub mod units;
pub mod variability;
pub mod visibility;

#[cfg(test)]
mod tests;

pub use stdlib_catalog::{
    parse_library_symbols, stdlib_catalog, stdlib_source, LibraryCategory, LibraryEntry,
    LibrarySymbol,
};

use ast_util::map_severity;
use extract::extract_members;
use extract::geometry::resolve_spatial_assemblies;
use resolve::{
    materialize_filtered_package_members, populate_element_uuids, resolve_inherited_view_kinds,
    resolve_semantic_metadata_extensions,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};
use sysmlv2_model::check::{
    constraint_checks, satisfaction_checks, validate_model_with, validate_semantics_with,
    ConstraintVerdict,
};
use sysmlv2_model::json::ResolvedModel;
use sysmlv2_model::model::{Model, ParsedSource};
use sysmlv2_model::prepared::PreparedLibrary;
use sysmlv2_syntax::ast::SourceUnit;
use sysmlv2_syntax::parser::parse_source;
use sysmlv2_syntax::print::print_source;
use syssur_model::{
    ConstraintVerdictItem, DefinitionGraph, DiagnosticItem, Span, VerificationStatus,
};

include!(concat!(env!("OUT_DIR"), "/stdlib_sources.rs"));

static PREPARED_STDLIB: OnceLock<Arc<PreparedLibrary>> = OnceLock::new();

pub(crate) fn stdlib_sources() -> &'static [(String, String)] {
    static SOURCES: OnceLock<Vec<(String, String)>> = OnceLock::new();
    SOURCES.get_or_init(|| {
        use std::io::Read;
        let mut decoder = flate2::read::GzDecoder::new(STDLIB_BUNDLE_GZ);
        let mut raw = Vec::new();
        decoder
            .read_to_end(&mut raw)
            .expect("decompress OMG SysML v2 stdlib bundle");
        let read_u32 = |pos: &mut usize| -> u32 {
            let end = *pos + 4;
            let bytes: [u8; 4] = raw[*pos..end]
                .try_into()
                .expect("truncated stdlib bundle header");
            *pos = end;
            u32::from_le_bytes(bytes)
        };
        let mut pos = 0usize;
        let count = read_u32(&mut pos) as usize;
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            let path_len = read_u32(&mut pos) as usize;
            let path = std::str::from_utf8(&raw[pos..pos + path_len])
                .expect("valid utf8 stdlib path")
                .to_owned();
            pos += path_len;
            let src_len = read_u32(&mut pos) as usize;
            let src = std::str::from_utf8(&raw[pos..pos + src_len])
                .expect("valid utf8 stdlib source")
                .to_owned();
            pos += src_len;
            out.push((path, src));
        }
        out
    })
}

/// Returns `true` once the OMG SysML v2 Standard Library has finished preparing.
pub fn is_stdlib_prepared() -> bool {
    PREPARED_STDLIB.get().is_some()
}

const SYSSUR_AMBIENT_NAME: &str = "syssur-ambient/DiagramLayout.sysml";
const SYSSUR_AMBIENT_METADATA: &str = "metadata def DiagramLayout {
    attribute data : ScalarValues::String;
}
metadata def GitDependency {
    attribute name : ScalarValues::String;
    attribute repo : ScalarValues::String;
    attribute rev : ScalarValues::String;
    attribute subdir : ScalarValues::String;
}
metadata def AlmItem {
    attribute provider : ScalarValues::String;
    attribute tracker : ScalarValues::String;
    attribute id : ScalarValues::String;
    attribute version : ScalarValues::String;
    attribute url : ScalarValues::String;
    attribute status : ScalarValues::String;
    attribute syncHash : ScalarValues::String;
}
metadata def MigrationSource {
    attribute xmiId : ScalarValues::String;
    attribute sourceKind : ScalarValues::String;
    attribute dialect : ScalarValues::String;
}
";

#[cfg(not(target_arch = "wasm32"))]
fn stdlib_content_key() -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (name, src) in stdlib_sources() {
        feed(name.as_bytes());
        feed(&[0]);
        feed(src.as_bytes());
        feed(&[0]);
    }
    feed(SYSSUR_AMBIENT_NAME.as_bytes());
    feed(&[0]);
    feed(SYSSUR_AMBIENT_METADATA.as_bytes());
    feed(&[0]);
    sysmlv2_model::ambient::mix_key(h)
}

fn build_prepared_standard_library() -> Arc<PreparedLibrary> {
    #[cfg(not(target_arch = "wasm32"))]
    let key = stdlib_content_key();

    #[cfg(not(target_arch = "wasm32"))]
    if let Some(cache_dir) = sysmlv2_model::libcache::default_cache_dir() {
        let cache_path = cache_dir.join(format!("syssur-stdlib-{key:016x}.prepared"));
        if let Some(cached) = PreparedLibrary::load_cache(&cache_path, key) {
            return Arc::new(cached);
        }
    }

    let build_fn = move || {
        let mut lib_model = Model::new();
        for (name, src) in stdlib_sources() {
            lib_model.add_library_source(name.as_str(), src.as_str());
        }
        sysmlv2_model::ambient::add_to(&mut lib_model);
        lib_model.add_library_source(SYSSUR_AMBIENT_NAME, SYSSUR_AMBIENT_METADATA);
        let prepared = PreparedLibrary::build(&lib_model).expect("prepare OMG SysML v2 stdlib");

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(cache_dir) = sysmlv2_model::libcache::default_cache_dir() {
            let _ = std::fs::create_dir_all(&cache_dir);
            let cache_path = cache_dir.join(format!("syssur-stdlib-{key:016x}.prepared"));
            let _ = prepared.save(&cache_path, key);
        }

        Arc::new(prepared)
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        // Build on an explicit 16 MiB stack so debug test threads never overflow.
        std::thread::Builder::new()
            .name("syssur-stdlib-prep".to_string())
            .stack_size(16 * 1024 * 1024)
            .spawn(build_fn)
            .map(|h| h.join().expect("stdlib prep thread panicked"))
            .unwrap_or_else(|_| build_fn())
    }
    #[cfg(target_arch = "wasm32")]
    {
        build_fn()
    }
}

fn prepared_standard_library() -> &'static Arc<PreparedLibrary> {
    PREPARED_STDLIB.get_or_init(build_prepared_standard_library)
}

#[derive(Clone, Debug)]
pub struct WorkspaceParseResult {
    pub graph: DefinitionGraph,
    pub parsed_units: BTreeMap<String, SourceUnit>,
}

pub struct SysmlEngine;

impl SysmlEngine {
    /// Parses all `.sysml` files, runs cross-file semantic validation and constraint
    /// evaluation via `sysmlv2-model` against the full OMG SysML v2 standard library,
    /// and extracts a unified `DefinitionGraph`.
    pub fn parse_workspace(files: &BTreeMap<String, String>) -> WorkspaceParseResult {
        Self::parse_workspace_with_libraries(files, &BTreeMap::new())
    }

    /// Parses all `.sysml` workspace files against both the bundled OMG SysML v2 standard
    /// library AND any user-mounted external custom model libraries (`.sysml`/`.kerml`).
    pub fn parse_workspace_with_libraries(
        files: &BTreeMap<String, String>,
        external_libraries: &BTreeMap<String, String>,
    ) -> WorkspaceParseResult {
        Self::parse_workspace_with_options(files, external_libraries, &lint::LintOptions::default())
    }

    /// Parses all `.sysml` workspace files with configurable `sysmlv2-lint` options.
    pub fn parse_workspace_with_options(
        files: &BTreeMap<String, String>,
        external_libraries: &BTreeMap<String, String>,
        lint_opts: &lint::LintOptions,
    ) -> WorkspaceParseResult {
        let mut graph = DefinitionGraph::default();
        let mut parsed_units = BTreeMap::new();
        let mut model = Model::new();
        prepared_standard_library()
            .clone()
            .install(&mut model)
            .expect("install OMG SysML v2 stdlib");

        let mut unit_files: Vec<String> = vec![String::new(); model.unit_count()];
        let mut seen_diags: BTreeSet<(String, usize, usize, String)> = BTreeSet::new();
        let mut user_units: Vec<(usize, String, String)> = Vec::new();

        for (lib_name, lib_content) in external_libraries {
            model.add_library_source(lib_name.clone(), lib_content);
            unit_files.push(lib_name.clone());
        }

        for (file, content) in files {
            let parsed = ParsedSource::new(file.clone(), content);
            for diag in parsed.diagnostics() {
                let start = diag.span.start as usize;
                let end = diag.span.end as usize;
                if seen_diags.insert((file.clone(), start, end, diag.message.clone())) {
                    graph.diagnostics.push(DiagnosticItem {
                        severity: map_severity(diag.severity),
                        message: diag.message.clone(),
                        span: Span::new(file, start, end),
                        rule: None,
                        is_lint: false,
                        fixes: Vec::new(),
                    });
                }
            }
            extract_members(file, None, None, &parsed.unit().members, &mut graph);
            parsed_units.insert(file.clone(), parsed.unit().clone());

            let unit_idx = unit_files.len();
            model.add_parsed_source(parsed);
            unit_files.push(file.clone());
            user_units.push((unit_idx, file.clone(), content.clone()));
        }
        resolve_spatial_assemblies(&parsed_units, &mut graph);
        resolve_inherited_view_kinds(&mut graph);
        resolve_semantic_metadata_extensions(&mut graph);
        materialize_filtered_package_members(&mut graph);
        populate_element_uuids(&mut graph);

        // Cross-file referential & semantic validation + constraint checks in one resolve pass.
        let mut resolved = ResolvedModel::build(&model);
        extract::resolve::enrich_graph_from_resolved(&mut resolved, &unit_files, &mut graph);
        extract::projection::build_semantic_graph_from_resolved(
            &mut resolved,
            &unit_files,
            &mut graph,
        );
        for (unit_idx, diag) in validate_model_with(&mut resolved, &model)
            .into_iter()
            .chain(validate_semantics_with(&mut resolved, &model))
        {
            if model.is_library_unit(unit_idx) {
                continue;
            }
            let file = unit_files
                .get(unit_idx)
                .cloned()
                .unwrap_or_else(|| "<workspace>".to_string());
            let start = diag.span.start as usize;
            let end = diag.span.end as usize;
            if seen_diags.insert((file.clone(), start, end, diag.message.clone())) {
                graph.diagnostics.push(DiagnosticItem {
                    severity: map_severity(diag.severity),
                    message: diag.message,
                    span: Span::new(file, start, end),
                    rule: None,
                    is_lint: false,
                    fixes: Vec::new(),
                });
            }
        }

        // Run configurable style/hygiene/best-practice lint rules via sysmlv2-lint.
        let borrowed_units: Vec<(usize, &str, &str)> = user_units
            .iter()
            .map(|(u, name, text)| (*u, name.as_str(), text.as_str()))
            .collect();
        for lint_diag in
            lint::run_workspace_lint(&mut resolved, &unit_files, &borrowed_units, lint_opts)
        {
            if seen_diags.insert((
                lint_diag.span.file.clone(),
                lint_diag.span.start,
                lint_diag.span.end,
                lint_diag.message.clone(),
            )) {
                graph.diagnostics.push(lint_diag);
            }
        }
        if lint_opts.enabled {
            for safety_diag in safety::run_iso26262_lint(&graph) {
                if seen_diags.insert((
                    safety_diag.span.file.clone(),
                    safety_diag.span.start,
                    safety_diag.span.end,
                    safety_diag.message.clone(),
                )) {
                    graph.diagnostics.push(safety_diag);
                }
            }
            for cyber_diag in cyber::run_iso21434_lint(&graph) {
                if seen_diags.insert((
                    cyber_diag.span.file.clone(),
                    cyber_diag.span.start,
                    cyber_diag.span.end,
                    cyber_diag.message.clone(),
                )) {
                    graph.diagnostics.push(cyber_diag);
                }
            }
            for suspect_diag in suspect::run_suspect_lint(&graph) {
                if seen_diags.insert((
                    suspect_diag.span.file.clone(),
                    suspect_diag.span.start,
                    suspect_diag.span.end,
                    suspect_diag.message.clone(),
                )) {
                    graph.diagnostics.push(suspect_diag);
                }
            }
        }
        for req_diag in req_engineering::run_req_engineering_lint(&graph, files, lint_opts.enabled)
        {
            if seen_diags.insert((
                req_diag.span.file.clone(),
                req_diag.span.start,
                req_diag.span.end,
                req_diag.message.clone(),
            )) {
                graph.diagnostics.push(req_diag);
            }
        }

        if graph
            .metadata_annotations
            .iter()
            .any(|a| a.metaclass.rsplit("::").next() == Some("SuspectBaseline"))
        {
            let rep = suspect::analyze_suspect_links(&graph);
            for (elem_id, status) in rep.impacted_elements {
                let impact = match status {
                    suspect::SuspectStatus::DirectSuspect => syssur_model::SuspectImpact::Direct,
                    suspect::SuspectStatus::TransitiveSuspect => {
                        syssur_model::SuspectImpact::Transitive
                    }
                    _ => continue,
                };
                graph.suspect_elements.insert(elem_id, impact);
            }
        }

        // Evaluate requirement & constraint verdicts via sysmlv2-model
        for check in constraint_checks(&model, &mut resolved)
            .into_iter()
            .chain(satisfaction_checks(&model, &mut resolved))
        {
            if model.is_library_unit(check.unit) {
                continue;
            }
            let file = unit_files
                .get(check.unit)
                .cloned()
                .unwrap_or_else(|| "<workspace>".to_string());
            let status = match check.verdict {
                ConstraintVerdict::Satisfied => VerificationStatus::Satisfied,
                ConstraintVerdict::Violated => VerificationStatus::Violated,
                ConstraintVerdict::Undecided(reason) => VerificationStatus::Undecided(reason),
            };
            let name = check.name.unwrap_or_else(|| check.element_type.to_string());
            graph.verdicts.push(ConstraintVerdictItem {
                name,
                context: check.context,
                status,
                span: Span::new(file, check.span.start as usize, check.span.end as usize),
            });
        }

        WorkspaceParseResult {
            graph,
            parsed_units,
        }
    }

    /// Formats a `.sysml` document using `sysmlv2-syntax`'s canonical printer.
    pub fn format_source(content: &str) -> String {
        let parsed = parse_source(content);
        if parsed.has_errors() {
            return content.to_string();
        }
        print_source(&parsed.unit)
    }
}
