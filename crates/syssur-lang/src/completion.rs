//! Context-aware SysML v2 autocomplete engine.
//!
//! Uses the syntax lexer to identify completion contexts and combines live graph,
//! external-library, standard-library, and keyword candidates.

use crate::stdlib_catalog::LibrarySymbol;
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::DefinitionGraph;

mod candidates;
mod context;
mod snippets;

use candidates::*;
use context::*;
use snippets::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CompletionKind {
    Keyword,
    Snippet,
    Package,
    Definition,
    Usage,
    Port,
    Attribute,
    Metadata,
    Stdlib,
    Library,
}

impl CompletionKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Keyword => "KW",
            Self::Snippet => "SNP",
            Self::Package => "PKG",
            Self::Definition => "DEF",
            Self::Usage => "USE",
            Self::Port => "PRT",
            Self::Attribute => "ATR",
            Self::Metadata => "MET",
            Self::Stdlib => "STD",
            Self::Library => "LIB",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    pub insert_text: String,
    pub kind: CompletionKind,
    pub detail: Option<String>,
    pub documentation: Option<String>,
    pub sort_rank: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionResult {
    pub replace_start: usize,
    pub replace_end: usize,
    pub trigger_auto: bool,
    pub items: Vec<CompletionItem>,
}

/// Computes context-aware SysML v2 completions at `cursor_byte` within `source`.
pub fn complete_at(
    source: &str,
    cursor_byte: usize,
    graph: &DefinitionGraph,
    external_libs: &BTreeMap<String, Vec<LibrarySymbol>>,
    include_stdlib: bool,
) -> CompletionResult {
    let cursor = clamp_char_boundary(source, cursor_byte);
    let bytes = source.as_bytes();
    let mut replace_start = cursor;
    while replace_start > 0 && is_ident_byte(bytes[replace_start - 1]) {
        replace_start -= 1;
    }
    replace_start = clamp_char_boundary(source, replace_start);
    let prefix = &source[replace_start..cursor];

    let ctx = detect_context(source, replace_start, cursor);
    if ctx == CompletionContext::Suppressed {
        return CompletionResult {
            replace_start,
            replace_end: cursor,
            trigger_auto: false,
            items: Vec::new(),
        };
    }

    let mut raw = Vec::new();
    let sources = CandidateSources {
        graph,
        external_libs,
        include_stdlib,
    };
    let trigger_auto = match &ctx {
        CompletionContext::NamespaceMember(ns) => {
            push_namespace_members(ns, &sources, &mut raw);
            true
        }
        CompletionContext::FeatureMember(chain) => {
            push_feature_chain_members(chain, &sources, &mut raw);
            true
        }
        CompletionContext::TypeOrSpecialization => {
            push_graph_definitions(graph, &mut raw);
            if include_stdlib {
                push_stdlib_types(&mut raw);
            }
            for (lib_name, syms) in external_libs {
                for sym in syms.iter().filter(|s| s.kind.contains("def")) {
                    push_candidate(
                        &mut raw,
                        sym.name.clone(),
                        sym.name.clone(),
                        CompletionKind::Library,
                        Some(format!("{lib_name} — {}", sym.kind)),
                        sym.doc.clone(),
                        4,
                    );
                }
            }
            true
        }
        CompletionContext::Metadata => {
            push_metadata_candidates(&sources, &mut raw);
            true
        }
        CompletionContext::Import => {
            push_import_candidates(&sources, &mut raw);
            true
        }
        CompletionContext::General => {
            push_graph_definitions(graph, &mut raw);
            for pu in graph.top_level_parts.values() {
                push_candidate(
                    &mut raw,
                    pu.name.clone(),
                    pu.name.clone(),
                    CompletionKind::Usage,
                    Some("part usage".to_string()),
                    None,
                    4,
                );
            }
            for pkg in graph.packages.values() {
                push_candidate(
                    &mut raw,
                    pkg.name.clone(),
                    pkg.name.clone(),
                    CompletionKind::Package,
                    Some(format!("package {}", pkg.id.as_str())),
                    None,
                    4,
                );
            }
            push_general_keywords_and_snippets(&mut raw);
            prefix.len() >= 2
        }
        CompletionContext::Suppressed => false,
    };

    let mut scored: Vec<(u8, u8, CompletionItem)> = raw
        .into_iter()
        .filter_map(|item| {
            let m = match_score(&item.label, prefix)?;
            Some((m, item.sort_rank, item))
        })
        .collect();

    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.label.len().cmp(&b.2.label.len()))
            .then_with(|| a.2.label.cmp(&b.2.label))
    });

    let mut seen = BTreeSet::new();
    let mut items = Vec::with_capacity(50);
    for (_, _, item) in scored {
        if seen.insert((item.label.clone(), item.kind)) {
            items.push(item);
            if items.len() >= 50 {
                break;
            }
        }
    }

    CompletionResult {
        replace_start,
        replace_end: cursor,
        trigger_auto: trigger_auto && !items.is_empty(),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SysmlEngine;

    fn sample_graph() -> DefinitionGraph {
        let mut files = BTreeMap::new();
        files.insert(
            "rover.sysml".to_string(),
            r#"package RoverPkg {
    port def PowerPort {
        attribute voltage : ScalarValues::Real;
    }
    part def Battery {
        out port pwrOut : PowerPort;
        attribute capacity : ScalarValues::Real;
    }
    part def Rover {
        part battery : Battery;
    }
    metadata def SafetyCritical;
}
"#
            .to_string(),
        );
        SysmlEngine::parse_workspace(&files).graph
    }

    #[test]
    fn suggests_types_and_stdlib_after_colon() {
        let g = sample_graph();
        let src = "package RoverPkg { part cell : B";
        let res = complete_at(src, src.len(), &g, &BTreeMap::new(), true);
        assert!(res.trigger_auto);
        assert_eq!(res.replace_start, src.len() - 1);
        assert!(res.items.iter().any(|i| i.label == "Battery"));

        let src_scalar = "package RoverPkg { attribute mass : ScalarValues::R";
        let res_ns = complete_at(src_scalar, src_scalar.len(), &g, &BTreeMap::new(), true);
        assert!(res_ns.trigger_auto);
        assert!(res_ns.items.iter().any(|i| i.label == "Real"));
    }

    #[test]
    fn suggests_namespace_members_after_double_colon() {
        let g = sample_graph();
        let src = "package X { part b : RoverPkg::";
        let res = complete_at(src, src.len(), &g, &BTreeMap::new(), false);
        assert!(res.trigger_auto);
        assert!(res.items.iter().any(|i| i.label == "Battery"));
        assert!(res.items.iter().any(|i| i.label == "PowerPort"));
    }

    #[test]
    fn suggests_ports_and_attributes_after_dot() {
        let g = sample_graph();
        let src = "package RoverPkg { part def X { part battery : Battery; connect battery.";
        let res = complete_at(src, src.len(), &g, &BTreeMap::new(), false);
        assert!(res.trigger_auto);
        assert!(res
            .items
            .iter()
            .any(|i| i.label == "pwrOut" && i.kind == CompletionKind::Port));
        assert!(res
            .items
            .iter()
            .any(|i| i.label == "capacity" && i.kind == CompletionKind::Attribute));
    }

    #[test]
    fn suggests_metadata_and_imports() {
        let g = sample_graph();
        let meta_src = "package RoverPkg { @S";
        let meta_res = complete_at(meta_src, meta_src.len(), &g, &BTreeMap::new(), true);
        assert!(meta_res.trigger_auto);
        assert!(meta_res.items.iter().any(|i| i.label == "SafetyCritical"));

        let imp_src = "package RoverPkg { import Sc";
        let imp_res = complete_at(imp_src, imp_src.len(), &g, &BTreeMap::new(), true);
        assert!(imp_res.trigger_auto);
        assert!(imp_res
            .items
            .iter()
            .any(|i| i.label.starts_with("ScalarValues")));
    }

    #[test]
    fn suppresses_inside_comments_and_strings() {
        let g = sample_graph();
        let cmt = "package P { // par";
        let cmt_res = complete_at(cmt, cmt.len(), &g, &BTreeMap::new(), true);
        assert!(cmt_res.items.is_empty());

        let str_src = "package P { attribute s = \"par";
        let str_res = complete_at(str_src, str_src.len(), &g, &BTreeMap::new(), true);
        assert!(str_res.items.is_empty());
    }
}
