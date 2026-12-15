//! Context-aware SysML v2 autocomplete engine.
//!
//! Uses `sysmlv2_syntax::lexer::tokenize` on the prefix around the cursor to detect
//! syntactic completion contexts (`Pkg::`, `partUsage.`, `: Type`, `@Metadata`, `import `,
//! or general statements/identifiers) and pulls candidates from:
//! - the live workspace [`DefinitionGraph`]
//! - mounted external libraries (`external_libs`)
//! - the embedded OMG SysML v2 Standard Library (`stdlib_catalog`)
//! - curated SysML v2 keywords and idiomatic snippets

use crate::stdlib_catalog::{parse_library_symbols, stdlib_catalog, stdlib_source, LibrarySymbol};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use sysmlv2_syntax::lexer::tokenize;
use sysmlv2_syntax::token::{Token, TokenKind};
use syssur_model::{DefinitionGraph, ElementId, SysmlElementKind};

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

#[derive(Clone, Debug, PartialEq, Eq)]
enum CompletionContext {
    Suppressed,
    NamespaceMember(String),
    FeatureMember(Vec<String>),
    TypeOrSpecialization,
    Metadata,
    Import,
    General,
}

fn cached_stdlib_symbols() -> &'static [(String, Vec<LibrarySymbol>)] {
    static CACHE: OnceLock<Vec<(String, Vec<LibrarySymbol>)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        stdlib_catalog()
            .iter()
            .filter_map(|entry| {
                let src = stdlib_source(&entry.rel_path)?;
                let syms = parse_library_symbols(&entry.rel_path, src, entry.category);
                Some((entry.package_name.clone(), syms))
            })
            .collect()
    })
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn cursor_in_comment_or_string(tokens: &[Token], source: &str, cursor: usize) -> bool {
    if tokens.iter().any(|tok| {
        matches!(
            tok.kind,
            TokenKind::String
                | TokenKind::LineNote
                | TokenKind::BlockNote
                | TokenKind::RegularComment
        ) && cursor > tok.span.start as usize
            && cursor <= tok.span.end as usize
    }) {
        return true;
    }

    // Handle unclosed string literals (`"...`) or block comments (`/* ...`) mid-edit.
    let bytes = &source.as_bytes()[..cursor.min(source.len())];
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
        } else if in_block_comment {
            if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if in_string {
            if b == b'\\' {
                i += 2;
            } else if b == b'"' {
                in_string = false;
                i += 1;
            } else {
                i += 1;
            }
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            in_line_comment = true;
            i += 2;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            in_block_comment = true;
            i += 2;
        } else if b == b'"' {
            in_string = true;
            i += 1;
        } else {
            i += 1;
        }
    }
    in_string || in_line_comment || in_block_comment
}

fn collect_colon_chain(sig_tokens: &[&Token], source: &str) -> Option<String> {
    if !sig_tokens
        .last()
        .is_some_and(|t| t.kind == TokenKind::ColonColon)
    {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    let mut idx = sig_tokens.len().saturating_sub(2);
    while let Some(tok) = sig_tokens.get(idx) {
        if matches!(tok.kind, TokenKind::Ident | TokenKind::UnrestrictedName) {
            parts.push(tok.text(source).trim_matches('\''));
        } else {
            break;
        }
        if idx >= 2 && sig_tokens[idx - 1].kind == TokenKind::ColonColon {
            idx -= 2;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        parts.reverse();
        Some(parts.join("::"))
    }
}

fn collect_dot_chain(sig_tokens: &[&Token], source: &str) -> Option<Vec<String>> {
    if !sig_tokens.last().is_some_and(|t| t.kind == TokenKind::Dot) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut idx = sig_tokens.len().saturating_sub(2);
    while let Some(tok) = sig_tokens.get(idx) {
        if matches!(tok.kind, TokenKind::Ident | TokenKind::UnrestrictedName) {
            parts.push(tok.text(source).trim_matches('\'').to_string());
        } else {
            break;
        }
        if idx >= 2 && sig_tokens[idx - 1].kind == TokenKind::Dot {
            idx -= 2;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        parts.reverse();
        Some(parts)
    }
}

fn detect_context(source: &str, replace_start: usize, cursor: usize) -> CompletionContext {
    let (tokens, _) = tokenize(source);
    if cursor_in_comment_or_string(&tokens, source, cursor) {
        return CompletionContext::Suppressed;
    }

    let sig_before: Vec<&Token> = tokens
        .iter()
        .filter(|t| {
            t.kind != TokenKind::Eof
                && !t.kind.is_trivia()
                && (t.span.end as usize) <= replace_start
        })
        .collect();

    if let Some(ns) = collect_colon_chain(&sig_before, source) {
        return CompletionContext::NamespaceMember(ns);
    }
    if let Some(chain) = collect_dot_chain(&sig_before, source) {
        return CompletionContext::FeatureMember(chain);
    }

    let last = sig_before.last().copied();
    let prev = sig_before
        .len()
        .checked_sub(2)
        .and_then(|i| sig_before.get(i).copied());

    if let Some(t) = last {
        match t.kind {
            TokenKind::At | TokenKind::AtAt | TokenKind::Hash => {
                return CompletionContext::Metadata;
            }
            TokenKind::Colon
            | TokenKind::ColonGt
            | TokenKind::ColonGtGt
            | TokenKind::ColonColonGt => {
                return CompletionContext::TypeOrSpecialization;
            }
            TokenKind::Ident => {
                let word = t.text(source);
                if matches!(word, "specializes" | "subsets" | "redefines" | "conjugates")
                    || (word == "by" && prev.is_some_and(|p| p.is_kw(source, "defined")))
                {
                    return CompletionContext::TypeOrSpecialization;
                }
                if word == "import"
                    || (word == "all" && prev.is_some_and(|p| p.is_kw(source, "import")))
                {
                    return CompletionContext::Import;
                }
            }
            _ => {}
        }
    }

    CompletionContext::General
}

fn push_candidate(
    out: &mut Vec<CompletionItem>,
    label: impl Into<String>,
    insert_text: impl Into<String>,
    kind: CompletionKind,
    detail: Option<String>,
    documentation: Option<String>,
    sort_rank: u8,
) {
    out.push(CompletionItem {
        label: label.into(),
        insert_text: insert_text.into(),
        kind,
        detail,
        documentation,
        sort_rank,
    });
}

fn push_graph_definitions(graph: &DefinitionGraph, out: &mut Vec<CompletionItem>) {
    for pd in graph.part_defs.values() {
        push_candidate(
            out,
            pd.name.clone(),
            pd.name.clone(),
            CompletionKind::Definition,
            Some(format!("part def ({})", pd.id.as_str())),
            None,
            1,
        );
    }
    for port_def in graph.port_defs.values() {
        push_candidate(
            out,
            port_def.name.clone(),
            port_def.name.clone(),
            CompletionKind::Definition,
            Some(format!("port def ({})", port_def.id.as_str())),
            None,
            1,
        );
    }
    for act in graph.actions.values().filter(|a| a.is_def) {
        push_candidate(
            out,
            act.name.clone(),
            act.name.clone(),
            CompletionKind::Definition,
            Some(format!("action def ({})", act.id.as_str())),
            None,
            1,
        );
    }
    for st in graph.states.values().filter(|s| s.is_def) {
        push_candidate(
            out,
            st.name.clone(),
            st.name.clone(),
            CompletionKind::Definition,
            Some(format!("state def ({})", st.id.as_str())),
            None,
            1,
        );
    }
    for req in graph.requirements.values() {
        push_candidate(
            out,
            req.name.clone(),
            req.name.clone(),
            CompletionKind::Definition,
            Some(format!("requirement ({})", req.id.as_str())),
            None,
            2,
        );
    }
    for view in graph.views.values().filter(|v| !v.is_usage) {
        push_candidate(
            out,
            view.name.clone(),
            view.name.clone(),
            CompletionKind::Definition,
            Some(format!("view def ({})", view.id.as_str())),
            None,
            2,
        );
    }
    for elem in graph.generic_elements.values().filter(|e| e.is_def) {
        push_candidate(
            out,
            elem.name.clone(),
            elem.name.clone(),
            CompletionKind::Definition,
            Some(format!("{:?} def ({})", elem.kind, elem.id.as_str())),
            elem.doc.clone(),
            2,
        );
    }
}

fn push_stdlib_types(out: &mut Vec<CompletionItem>) {
    for (scalar, doc) in [
        ("ScalarValues::Real", "IEEE 64-bit real scalar"),
        ("ScalarValues::Integer", "Signed integer scalar"),
        ("ScalarValues::Natural", "Non-negative integer scalar"),
        ("ScalarValues::Positive", "Positive integer scalar"),
        ("ScalarValues::Boolean", "Logical true/false scalar"),
        ("ScalarValues::String", "UTF-8 string scalar"),
        ("Real", "ScalarValues::Real"),
        ("Integer", "ScalarValues::Integer"),
        ("Boolean", "ScalarValues::Boolean"),
        ("String", "ScalarValues::String"),
    ] {
        push_candidate(
            out,
            scalar,
            scalar,
            CompletionKind::Stdlib,
            Some("SysML v2 ScalarValues".to_string()),
            Some(doc.to_string()),
            3,
        );
    }
    for (pkg, syms) in cached_stdlib_symbols() {
        if !matches!(
            pkg.as_str(),
            "ScalarValues" | "ISQ" | "ISQBase" | "SI" | "SysML" | "Ports" | "Items" | "Parts"
        ) {
            continue;
        }
        for s in syms
            .iter()
            .filter(|s| {
                s.kind.contains("def")
                    || matches!(
                        s.kind.as_str(),
                        "datatype" | "class" | "struct" | "classifier"
                    )
            })
            .take(40)
        {
            let label = format!("{pkg}::{}", s.name);
            push_candidate(
                out,
                label.clone(),
                label,
                CompletionKind::Stdlib,
                Some(s.kind.clone()),
                s.doc.clone(),
                4,
            );
        }
    }
}

fn push_namespace_members(
    ns: &str,
    graph: &DefinitionGraph,
    external_libs: &BTreeMap<String, Vec<LibrarySymbol>>,
    include_stdlib: bool,
    out: &mut Vec<CompletionItem>,
) {
    let prefix = format!("{ns}::");

    // 1. Subpackages and definitions/usages in workspace graph
    for pkg in graph.packages.values() {
        if let Some(rest) = pkg.id.as_str().strip_prefix(&prefix) {
            if !rest.is_empty() && !rest.contains("::") {
                push_candidate(
                    out,
                    rest,
                    rest,
                    CompletionKind::Package,
                    Some(format!("package {}", pkg.id.as_str())),
                    None,
                    1,
                );
            }
        }
    }

    let mut push_if_direct = |id: &ElementId, name: &str, kind: CompletionKind, detail: &str| {
        if let Some(rest) = id.as_str().strip_prefix(&prefix) {
            if !rest.is_empty() && !rest.contains("::") {
                push_candidate(out, name, name, kind, Some(detail.to_string()), None, 1);
            }
        }
    };

    for pd in graph.part_defs.values() {
        push_if_direct(&pd.id, &pd.name, CompletionKind::Definition, "part def");
    }
    for port in graph.port_defs.values() {
        push_if_direct(&port.id, &port.name, CompletionKind::Definition, "port def");
    }
    for pu in graph.top_level_parts.values() {
        push_if_direct(&pu.id, &pu.name, CompletionKind::Usage, "part");
    }
    for act in graph.actions.values() {
        let k = if act.is_def {
            CompletionKind::Definition
        } else {
            CompletionKind::Usage
        };
        push_if_direct(
            &act.id,
            &act.name,
            k,
            if act.is_def { "action def" } else { "action" },
        );
    }
    for st in graph.states.values() {
        let k = if st.is_def {
            CompletionKind::Definition
        } else {
            CompletionKind::Usage
        };
        push_if_direct(
            &st.id,
            &st.name,
            k,
            if st.is_def { "state def" } else { "state" },
        );
    }
    for req in graph.requirements.values() {
        push_if_direct(
            &req.id,
            &req.name,
            CompletionKind::Definition,
            "requirement",
        );
    }
    for view in graph.views.values() {
        push_if_direct(
            &view.id,
            &view.name,
            if view.is_usage {
                CompletionKind::Usage
            } else {
                CompletionKind::Definition
            },
            if view.is_usage { "view" } else { "view def" },
        );
    }
    for elem in graph.generic_elements.values() {
        push_if_direct(
            &elem.id,
            &elem.name,
            if elem.is_def {
                CompletionKind::Definition
            } else {
                CompletionKind::Usage
            },
            &format!("{:?}", elem.kind),
        );
    }

    // 2. Embedded OMG SysML v2 Standard Library
    if include_stdlib {
        for (pkg, syms) in cached_stdlib_symbols() {
            if pkg == ns || pkg.ends_with(&format!("::{ns}")) {
                for sym in syms {
                    let kind = if sym.kind.contains("package") {
                        CompletionKind::Package
                    } else {
                        CompletionKind::Stdlib
                    };
                    push_candidate(
                        out,
                        sym.name.clone(),
                        sym.name.clone(),
                        kind,
                        Some(format!("{pkg} — {}", sym.kind)),
                        sym.doc.clone(),
                        2,
                    );
                }
            }
        }
    }

    // 3. Mounted external libraries
    for (lib_name, syms) in external_libs {
        for sym in syms {
            if sym.qualified_name.starts_with(&prefix) {
                let member = &sym.qualified_name[prefix.len()..];
                if !member.is_empty() && !member.contains("::") {
                    push_candidate(
                        out,
                        member,
                        member,
                        CompletionKind::Library,
                        Some(format!("{lib_name} — {}", sym.kind)),
                        sym.doc.clone(),
                        2,
                    );
                }
            } else if lib_name == ns && !sym.name.is_empty() {
                push_candidate(
                    out,
                    sym.name.clone(),
                    sym.name.clone(),
                    CompletionKind::Library,
                    Some(format!("{lib_name} — {}", sym.kind)),
                    sym.doc.clone(),
                    2,
                );
            }
        }
    }

    // `::*` wildcard import convenience when inside or starting namespace member list
    push_candidate(
        out,
        "*",
        "*",
        CompletionKind::Keyword,
        Some(format!("Import all members of {ns}")),
        None,
        8,
    );
}

fn push_part_def_features(
    def_id: &ElementId,
    graph: &DefinitionGraph,
    out: &mut Vec<CompletionItem>,
) {
    let Some(pd) = graph.resolve_part_def(def_id) else {
        return;
    };
    for port in &pd.ports {
        push_candidate(
            out,
            port.name.clone(),
            port.name.clone(),
            CompletionKind::Port,
            Some(format!(
                "port : {}",
                port.port_def
                    .as_ref()
                    .map(|p| p.short_name())
                    .unwrap_or("<untyped>")
            )),
            None,
            1,
        );
    }
    for part in &pd.parts {
        push_candidate(
            out,
            part.name.clone(),
            part.name.clone(),
            CompletionKind::Usage,
            Some(format!(
                "part : {}",
                part.type_def
                    .as_ref()
                    .map(|p| p.short_name())
                    .unwrap_or("<untyped>")
            )),
            None,
            1,
        );
    }
    for attr in &pd.attribute_usages {
        push_candidate(
            out,
            attr.name.clone(),
            attr.name.clone(),
            CompletionKind::Attribute,
            Some(format!(
                "attribute{}",
                attr.type_name
                    .as_deref()
                    .map(|t| format!(" : {t}"))
                    .unwrap_or_default()
            )),
            None,
            1,
        );
    }
    for attr in &pd.attributes {
        push_candidate(
            out,
            attr.clone(),
            attr.clone(),
            CompletionKind::Attribute,
            Some("attribute".to_string()),
            None,
            2,
        );
    }
}

fn push_feature_chain_members(
    chain: &[String],
    graph: &DefinitionGraph,
    out: &mut Vec<CompletionItem>,
) {
    let Some(head) = chain.first() else {
        return;
    };

    // Locate starting usage or definition matching `head`.
    let mut current_part_def: Option<ElementId> = None;
    let mut current_port_def: Option<ElementId> = None;
    let mut nested_parts: Vec<&syssur_model::PartUsage> = Vec::new();
    let mut inline_ports: Vec<&syssur_model::PortUsage> = Vec::new();
    let mut inline_attrs: Vec<&syssur_model::AttributeUsage> = Vec::new();

    if let Some(pd) = graph
        .part_defs
        .values()
        .find(|pd| pd.name == *head || pd.id.short_name() == head)
    {
        current_part_def = Some(pd.id.clone());
    } else if let Some(pu) = graph
        .top_level_parts
        .values()
        .find(|pu| pu.name == *head || pu.id.short_name() == head)
    {
        current_part_def = pu.type_def.clone();
        nested_parts.extend(&pu.nested_parts);
        inline_ports.extend(&pu.ports);
        inline_attrs.extend(&pu.attributes);
    } else {
        // Search nested parts & ports inside all PartDefs.
        'search: for pd in graph.part_defs.values() {
            for np in &pd.parts {
                if np.name == *head {
                    current_part_def = np.type_def.clone();
                    nested_parts.extend(&np.nested_parts);
                    inline_ports.extend(&np.ports);
                    inline_attrs.extend(&np.attributes);
                    break 'search;
                }
            }
            for port in &pd.ports {
                if port.name == *head {
                    current_port_def = port.port_def.clone();
                    break 'search;
                }
            }
        }
    }

    // Walk remaining `.` hops in chain.
    for step in chain.iter().skip(1) {
        let mut advanced = false;
        if let Some(ref pd_id) = current_part_def.clone() {
            if let Some(pd) = graph.resolve_part_def(pd_id) {
                if let Some(np) = pd.parts.iter().find(|p| p.name == *step) {
                    current_part_def = np.type_def.clone();
                    current_port_def = None;
                    nested_parts = np.nested_parts.iter().collect();
                    inline_ports = np.ports.iter().collect();
                    inline_attrs = np.attributes.iter().collect();
                    advanced = true;
                } else if let Some(port) = pd.ports.iter().find(|p| p.name == *step) {
                    current_part_def = None;
                    current_port_def = port.port_def.clone();
                    nested_parts.clear();
                    inline_ports.clear();
                    inline_attrs.clear();
                    advanced = true;
                }
            }
        }
        if !advanced {
            if let Some(np) = nested_parts.iter().find(|p| p.name == *step).copied() {
                current_part_def = np.type_def.clone();
                nested_parts = np.nested_parts.iter().collect();
                inline_ports = np.ports.iter().collect();
                inline_attrs = np.attributes.iter().collect();
            } else {
                current_part_def = None;
                current_port_def = None;
                nested_parts.clear();
                inline_ports.clear();
                inline_attrs.clear();
                break;
            }
        }
    }

    if let Some(ref pd_id) = current_part_def {
        push_part_def_features(pd_id, graph, out);
    }
    if let Some(ref port_id) = current_port_def {
        if let Some(port_def) = graph.port_defs.get(port_id).or_else(|| {
            graph
                .port_defs
                .values()
                .find(|p| p.name == port_id.short_name())
        }) {
            for feat in &port_def.features {
                push_candidate(
                    out,
                    feat.clone(),
                    feat.clone(),
                    CompletionKind::Attribute,
                    Some(format!("feature on {}", port_def.name)),
                    None,
                    1,
                );
            }
            for np in &port_def.nested_ports {
                push_candidate(
                    out,
                    np.name.clone(),
                    np.name.clone(),
                    CompletionKind::Port,
                    Some(format!("port on {}", port_def.name)),
                    None,
                    1,
                );
            }
        }
    }
    for np in nested_parts {
        push_candidate(
            out,
            np.name.clone(),
            np.name.clone(),
            CompletionKind::Usage,
            Some("part".to_string()),
            None,
            1,
        );
    }
    for port in inline_ports {
        push_candidate(
            out,
            port.name.clone(),
            port.name.clone(),
            CompletionKind::Port,
            Some("port".to_string()),
            None,
            1,
        );
    }
    for attr in inline_attrs {
        push_candidate(
            out,
            attr.name.clone(),
            attr.name.clone(),
            CompletionKind::Attribute,
            Some("attribute".to_string()),
            None,
            1,
        );
    }
}

fn push_metadata_candidates(
    graph: &DefinitionGraph,
    external_libs: &BTreeMap<String, Vec<LibrarySymbol>>,
    include_stdlib: bool,
    out: &mut Vec<CompletionItem>,
) {
    for meta in graph
        .generic_elements
        .values()
        .filter(|e| e.kind == SysmlElementKind::Metadata && e.is_def)
    {
        push_candidate(
            out,
            meta.name.clone(),
            meta.name.clone(),
            CompletionKind::Metadata,
            Some("metadata def".to_string()),
            meta.doc.clone(),
            1,
        );
    }
    push_candidate(
        out,
        "DiagramLayout",
        "DiagramLayout",
        CompletionKind::Metadata,
        Some("Syssur diagram layout metadata".to_string()),
        None,
        2,
    );
    push_candidate(
        out,
        "AlmItem",
        "AlmItem",
        CompletionKind::Metadata,
        Some("Syssur ALM / Codebeamer / OSLC sync binding metadata".to_string()),
        None,
        2,
    );
    push_candidate(
        out,
        "MigrationSource",
        "MigrationSource",
        CompletionKind::Metadata,
        Some("Syssur SysML v1 migration source traceability metadata".to_string()),
        None,
        2,
    );
    for (kw, detail) in [
        ("Asil", "ISO 26262 ASIL classification metadata (@Asil)"),
        (
            "AsilDecomposition",
            "ISO 26262-9 ASIL decomposition metadata (@AsilDecomposition)",
        ),
        (
            "FreedomFromInterference",
            "ISO 26262-9 Freedom From Interference justification (@FreedomFromInterference)",
        ),
        (
            "FailureMode",
            "ISO 26262 FMEA/FTA failure mode metadata (@FailureMode)",
        ),
        (
            "FaultTreeGate",
            "ISO 26262 FTA logic gate override metadata (@FaultTreeGate)",
        ),
        ("Asset", "ISO 21434 cybersecurity asset metadata (@Asset)"),
        ("Threat", "ISO 21434 threat scenario metadata (@Threat)"),
        (
            "AttackVector",
            "ISO 21434 MITRE CWE attack step metadata (@AttackVector)",
        ),
        (
            "CyberControl",
            "ISO 21434 cybersecurity countermeasure metadata (@CyberControl)",
        ),
        ("CAL", "ISO 21434 Cybersecurity Assurance Level (@CAL)"),
        (
            "Requires",
            "MBPLE cross-variation implication constraint (@Requires)",
        ),
        ("Excludes", "MBPLE mutual exclusion constraint (@Excludes)"),
        (
            "VariantGroup",
            "MBPLE variation point discipline & cardinality (@VariantGroup)",
        ),
        (
            "SuspectBaseline",
            "SysML v2 traceability upstream baseline fingerprint (@SuspectBaseline)",
        ),
        (
            "LinkReview",
            "SysML v2 traceability suspect link acknowledgement (@LinkReview)",
        ),
        (
            "IdScheme",
            "Requirements automatic numbering scheme (@IdScheme)",
        ),
        (
            "GlossaryTerm",
            "Requirements domain glossary term & constraint binding (@GlossaryTerm)",
        ),
        ("Ecu", "AUTOSAR ECU instance / machine metadata (@Ecu)"),
        (
            "SwComponent",
            "AUTOSAR Classic/Adaptive software component metadata (@SwComponent)",
        ),
        (
            "Runnable",
            "AUTOSAR SW-C runnable entity metadata (@Runnable)",
        ),
        (
            "SenderReceiver",
            "AUTOSAR Classic Sender-Receiver interface metadata (@SenderReceiver)",
        ),
        (
            "ClientServer",
            "AUTOSAR Classic Client-Server interface metadata (@ClientServer)",
        ),
        (
            "ServiceInterface",
            "AUTOSAR Adaptive SOME/IP Service-Interface metadata (@ServiceInterface)",
        ),
        (
            "AutosarDataType",
            "AUTOSAR ImplementationDataType mapping metadata (@AutosarDataType)",
        ),
        (
            "malfunction",
            "ISO 26262 MalfunctioningBehavior semantic prefix (#malfunction)",
        ),
        (
            "hazardousEvent",
            "ISO 26262 HazardousEvent semantic prefix (#hazardousEvent)",
        ),
        (
            "safetyGoal",
            "ISO 26262 SafetyGoal semantic prefix (#safetyGoal)",
        ),
        (
            "fsr",
            "ISO 26262 FunctionalSafetyRequirement semantic prefix (#fsr)",
        ),
        (
            "tsr",
            "ISO 26262 TechnicalSafetyRequirement semantic prefix (#tsr)",
        ),
        ("asset", "ISO 21434 CyberAsset semantic prefix (#asset)"),
        (
            "damageScenario",
            "ISO 21434 DamageScenario semantic prefix (#damageScenario)",
        ),
        (
            "threatScenario",
            "ISO 21434 ThreatScenario semantic prefix (#threatScenario)",
        ),
        (
            "attackPath",
            "ISO 21434 AttackPath semantic prefix (#attackPath)",
        ),
        (
            "cyberGoal",
            "ISO 21434 CybersecurityGoal semantic prefix (#cyberGoal)",
        ),
        (
            "cyberControl",
            "ISO 21434 CybersecurityControl semantic prefix (#cyberControl)",
        ),
    ] {
        push_candidate(
            out,
            kw,
            kw,
            CompletionKind::Metadata,
            Some(detail.to_string()),
            None,
            2,
        );
    }
    if include_stdlib {
        for (pkg, syms) in cached_stdlib_symbols() {
            for s in syms.iter().filter(|s| s.kind == "metadata def") {
                push_candidate(
                    out,
                    s.name.clone(),
                    s.name.clone(),
                    CompletionKind::Metadata,
                    Some(format!("{pkg} metadata def")),
                    s.doc.clone(),
                    3,
                );
            }
        }
    }
    for (lib_name, syms) in external_libs {
        for s in syms.iter().filter(|s| s.kind.contains("metadata")) {
            push_candidate(
                out,
                s.name.clone(),
                s.name.clone(),
                CompletionKind::Metadata,
                Some(format!("{lib_name} metadata")),
                s.doc.clone(),
                3,
            );
        }
    }
}

fn push_import_candidates(
    graph: &DefinitionGraph,
    external_libs: &BTreeMap<String, Vec<LibrarySymbol>>,
    include_stdlib: bool,
    out: &mut Vec<CompletionItem>,
) {
    for pkg in graph.packages.values() {
        let qn = pkg.id.as_str();
        push_candidate(
            out,
            format!("{qn}::*"),
            format!("{qn}::*;"),
            CompletionKind::Package,
            Some("Import all members from workspace package".to_string()),
            None,
            1,
        );
        push_candidate(
            out,
            qn.to_string(),
            qn.to_string(),
            CompletionKind::Package,
            Some("Workspace package".to_string()),
            None,
            2,
        );
    }
    if include_stdlib {
        for entry in stdlib_catalog() {
            let pkg = &entry.package_name;
            let rank = if matches!(
                pkg.as_str(),
                "ScalarValues" | "ISQ" | "SI" | "Views" | "SysML"
            ) {
                2
            } else {
                4
            };
            push_candidate(
                out,
                format!("{pkg}::*"),
                format!("{pkg}::*;"),
                CompletionKind::Stdlib,
                Some(entry.category.label().to_string()),
                None,
                rank,
            );
        }
    }
    for lib_name in external_libs.keys() {
        push_candidate(
            out,
            format!("{lib_name}::*"),
            format!("{lib_name}::*;"),
            CompletionKind::Library,
            Some("External library package".to_string()),
            None,
            3,
        );
    }
}

fn push_general_keywords_and_snippets(out: &mut Vec<CompletionItem>) {
    const SNIPPETS: &[(&str, &str, &str)] = &[
        (
            "part def",
            "part def Name {\n    \n}",
            "Define a part block",
        ),
        (
            "part",
            "part name : Type;",
            "Instantiate a typed part usage",
        ),
        (
            "port def",
            "port def Name {\n    \n}",
            "Define a port interface",
        ),
        ("in port", "in port name : Type;", "Input port usage"),
        ("out port", "out port name : Type;", "Output port usage"),
        (
            "attribute",
            "attribute name : Real;",
            "Typed attribute usage",
        ),
        ("item def", "item def Name;", "Define an item type"),
        (
            "action def",
            "action def Name {\n    \n}",
            "Define an action",
        ),
        (
            "state def",
            "state def Name {\n    \n}",
            "Define a state machine",
        ),
        (
            "requirement def",
            "requirement def Name {\n    doc /* */\n}",
            "Define a requirement",
        ),
        (
            "requirement",
            "requirement name : ReqDef;",
            "Requirement usage",
        ),
        (
            "constraint def",
            "constraint def Name {\n    \n}",
            "Constraint definition",
        ),
        (
            "calc def",
            "calc def Name {\n    in x : Real;\n    return : Real;\n}",
            "Calculation definition",
        ),
        (
            "enum def",
            "enum def Name {\n    enum literal;\n}",
            "Enumeration definition",
        ),
        (
            "view",
            "view Name : StandardViewDefinitions::GeneralView {\n    expose *;\n}",
            "SysML v2 view usage",
        ),
        ("view def", "view def Name;", "SysML v2 view definition"),
        (
            "private import",
            "private import ScalarValues::*;",
            "Private namespace import",
        ),
        ("public import", "public import ", "Public namespace import"),
        ("package", "package Name {\n    \n}", "SysML v2 package"),
        (
            "connect ... to ...",
            "connect src to dst;",
            "Connect two features/ports",
        ),
        (
            "satisfy ... by ...",
            "satisfy req by impl;",
            "Requirement satisfaction link",
        ),
        (
            "verify ... by ...",
            "verify req by testCase;",
            "Requirement verification link",
        ),
        (
            "allocate ... to ...",
            "allocate source to target;",
            "Allocation link",
        ),
        (
            "doc /* ... */",
            "doc /* Documentation */",
            "Documentation block",
        ),
    ];
    for (label, insert_text, detail) in SNIPPETS {
        push_candidate(
            out,
            *label,
            *insert_text,
            CompletionKind::Snippet,
            Some((*detail).to_string()),
            None,
            3,
        );
    }

    const KEYWORDS: &[&str] = &[
        "about",
        "abstract",
        "accept",
        "action",
        "actor",
        "alias",
        "allocate",
        "analysis",
        "assert",
        "assign",
        "assume",
        "attribute",
        "bind",
        "calc",
        "case",
        "comment",
        "concern",
        "connect",
        "connection",
        "constraint",
        "decide",
        "def",
        "dependency",
        "derived",
        "doc",
        "else",
        "end",
        "entry",
        "enum",
        "exhibit",
        "exit",
        "expose",
        "filter",
        "first",
        "flow",
        "fork",
        "frame",
        "from",
        "if",
        "import",
        "in",
        "include",
        "individual",
        "inout",
        "interface",
        "item",
        "join",
        "merge",
        "message",
        "metadata",
        "namespace",
        "objective",
        "occurrence",
        "out",
        "package",
        "parallel",
        "part",
        "perform",
        "port",
        "private",
        "protected",
        "public",
        "redefines",
        "ref",
        "render",
        "rendering",
        "require",
        "requirement",
        "return",
        "satisfy",
        "send",
        "snapshot",
        "specializes",
        "stakeholder",
        "standard",
        "state",
        "subject",
        "subsets",
        "succession",
        "then",
        "timeslice",
        "to",
        "transition",
        "use",
        "variant",
        "variation",
        "verification",
        "verify",
        "via",
        "view",
        "viewpoint",
    ];
    for kw in KEYWORDS {
        push_candidate(
            out,
            *kw,
            *kw,
            CompletionKind::Keyword,
            Some("SysML v2 keyword".to_string()),
            None,
            5,
        );
    }
}

fn match_score(label: &str, prefix: &str) -> Option<u8> {
    if prefix.is_empty() {
        return Some(1);
    }
    let label_lc = label.to_ascii_lowercase();
    let pref_lc = prefix.to_ascii_lowercase();
    if label_lc == pref_lc {
        Some(0)
    } else if label.starts_with(prefix) {
        Some(1)
    } else if label_lc.starts_with(&pref_lc) {
        Some(2)
    } else if label_lc.contains(&pref_lc) {
        Some(3)
    } else {
        // Ordered subsequence match for quick camelCase/acronym typing (e.g., `pd` -> `part def`)
        let mut chars = pref_lc.chars();
        let mut target = chars.next();
        for c in label_lc.chars() {
            if Some(c) == target {
                target = chars.next();
                if target.is_none() {
                    return Some(4);
                }
            }
        }
        None
    }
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
    let trigger_auto = match &ctx {
        CompletionContext::NamespaceMember(ns) => {
            push_namespace_members(ns, graph, external_libs, include_stdlib, &mut raw);
            true
        }
        CompletionContext::FeatureMember(chain) => {
            push_feature_chain_members(chain, graph, &mut raw);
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
            push_metadata_candidates(graph, external_libs, include_stdlib, &mut raw);
            true
        }
        CompletionContext::Import => {
            push_import_candidates(graph, external_libs, include_stdlib, &mut raw);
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
