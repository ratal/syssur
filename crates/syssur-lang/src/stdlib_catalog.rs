//! Read-only catalog and symbol extraction for the embedded OMG SysML v2.0
//! Standard Library (Kernel, Systems, and Domain libraries) plus mounted external libraries.

use crate::interchange::normative_library_uuid;
use crate::stdlib_sources;
use std::sync::OnceLock;
use sysmlv2_syntax::ast::{DefKind, Member, MemberKind, UsageKind};
use sysmlv2_syntax::parser::{parse_kerml_source, parse_source};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LibraryCategory {
    SyssurDomain,
    Systems,
    Domain,
    Kernel,
    External,
}

impl LibraryCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::SyssurDomain => "Syssur Domain Libraries",
            Self::Systems => "Systems Model Library (§9.2)",
            Self::Domain => "Domain Libraries (§9.3–§9.8)",
            Self::Kernel => "Kernel Libraries (KerML)",
            Self::External => "External Libraries",
        }
    }

    pub fn is_kerml(self) -> bool {
        matches!(self, Self::Kernel)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryEntry {
    pub category: LibraryCategory,
    pub rel_path: String,
    pub package_name: String,
    pub is_standard: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibrarySymbol {
    pub name: String,
    pub qualified_name: String,
    pub kind: String,
    pub doc: Option<String>,
    pub span_start: usize,
    pub span_end: usize,
    pub normative_uuid: String,
}

fn category_for_path(rel_path: &str) -> LibraryCategory {
    if rel_path.starts_with("Syssur Libraries/") {
        LibraryCategory::SyssurDomain
    } else if rel_path.starts_with("Systems Library/") {
        LibraryCategory::Systems
    } else if rel_path.starts_with("Domain Libraries/") {
        LibraryCategory::Domain
    } else {
        LibraryCategory::Kernel
    }
}

fn infer_package_header(rel_path: &str, src: &str) -> (String, bool) {
    for line in src.lines().take(12) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("standard library package ") {
            let name = rest
                .split(|c: char| c.is_whitespace() || c == '{' || c == ';')
                .next()
                .unwrap_or("")
                .trim_matches('\'')
                .to_string();
            if !name.is_empty() {
                return (name, true);
            }
        } else if let Some(rest) = trimmed.strip_prefix("library package ") {
            let name = rest
                .split(|c: char| c.is_whitespace() || c == '{' || c == ';')
                .next()
                .unwrap_or("")
                .trim_matches('\'')
                .to_string();
            if !name.is_empty() {
                return (name, false);
            }
        } else if let Some(rest) = trimmed.strip_prefix("package ") {
            let name = rest
                .split(|c: char| c.is_whitespace() || c == '{' || c == ';')
                .next()
                .unwrap_or("")
                .trim_matches('\'')
                .to_string();
            if !name.is_empty() {
                return (name, false);
            }
        }
    }
    let fallback = std::path::Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_path)
        .to_string();
    (fallback, false)
}

/// Returns the catalog of all 94 bundled OMG SysML v2.0 & KerML standard library files.
pub fn stdlib_catalog() -> &'static [LibraryEntry] {
    static CATALOG: OnceLock<Vec<LibraryEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut out: Vec<LibraryEntry> = stdlib_sources()
            .iter()
            .map(|(rel_path, src)| {
                let (package_name, is_standard) = infer_package_header(rel_path, src);
                LibraryEntry {
                    category: category_for_path(rel_path),
                    rel_path: rel_path.clone(),
                    package_name,
                    is_standard,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            a.category
                .cmp(&b.category)
                .then_with(|| a.package_name.cmp(&b.package_name))
        });
        out
    })
}

/// Returns the bundled source text for a standard library file by relative path
/// (or matching package name).
pub fn stdlib_source(rel_path_or_pkg: &str) -> Option<&'static str> {
    if let Some((_, src)) = stdlib_sources()
        .iter()
        .find(|(path, _)| path == rel_path_or_pkg)
    {
        return Some(src.as_str());
    }
    let entry = stdlib_catalog()
        .iter()
        .find(|e| e.package_name == rel_path_or_pkg)?;
    stdlib_sources()
        .iter()
        .find(|(path, _)| path == &entry.rel_path)
        .map(|(_, src)| src.as_str())
}

fn extract_doc(body: Option<&[Member]>) -> Option<String> {
    let members = body?;
    for m in members {
        if let MemberKind::Doc(d) = &m.kind {
            let text = d.body.trim();
            if !text.is_empty() {
                return Some(text.to_string());
            }
        }
    }
    None
}

fn def_kind_label(kind: DefKind) -> &'static str {
    match kind {
        DefKind::Part => "part def",
        DefKind::Port => "port def",
        DefKind::Attribute => "attribute def",
        DefKind::Enum => "enum def",
        DefKind::Item => "item def",
        DefKind::Occurrence => "occurrence def",
        DefKind::Individual => "individual def",
        DefKind::Connection => "connection def",
        DefKind::Interface => "interface def",
        DefKind::Allocation => "allocation def",
        DefKind::Flow => "flow def",
        DefKind::Action => "action def",
        DefKind::State => "state def",
        DefKind::Calc => "calc def",
        DefKind::Constraint => "constraint def",
        DefKind::Requirement => "requirement def",
        DefKind::Concern => "concern def",
        DefKind::Case => "case def",
        DefKind::Analysis => "analysis def",
        DefKind::Verification => "verification def",
        DefKind::UseCase => "use case def",
        DefKind::View => "view def",
        DefKind::Viewpoint => "viewpoint def",
        DefKind::Rendering => "rendering def",
        DefKind::Metadata => "metadata def",
        DefKind::DataType => "datatype",
        DefKind::Class => "class",
        DefKind::Struct => "struct",
        DefKind::Classifier => "classifier",
        DefKind::Function => "function",
        DefKind::Behavior => "behavior",
        _ => "def",
    }
}

fn usage_kind_label(kind: UsageKind) -> &'static str {
    match kind {
        UsageKind::Attribute => "attribute",
        UsageKind::Enum => "enum",
        UsageKind::Occurrence => "occurrence",
        UsageKind::Item => "item",
        UsageKind::Metadata => "metadata",
        UsageKind::Part => "part",
        UsageKind::Port => "port",
        UsageKind::Connection => "connection",
        UsageKind::Interface => "interface",
        UsageKind::Allocation => "allocation",
        UsageKind::Flow => "flow",
        UsageKind::Action => "action",
        UsageKind::State => "state",
        UsageKind::Calc => "calc",
        UsageKind::Constraint => "constraint",
        UsageKind::Requirement => "requirement",
        UsageKind::Concern => "concern",
        UsageKind::Case => "case",
        UsageKind::Analysis => "analysis",
        UsageKind::Verification => "verification",
        UsageKind::UseCase => "use case",
        UsageKind::View => "view",
        UsageKind::Viewpoint => "viewpoint",
        UsageKind::Rendering => "rendering",
        _ => "feature",
    }
}

fn collect_symbols_from_members(
    members: &[Member],
    scope: Option<&str>,
    is_kerml: bool,
    depth: usize,
    out: &mut Vec<LibrarySymbol>,
) {
    if depth > 2 {
        return;
    }
    for m in members {
        match &m.kind {
            MemberKind::Package(pkg) => {
                let name = pkg
                    .id
                    .name
                    .as_ref()
                    .or(pkg.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let qn = match scope {
                    Some(s) => format!("{s}::{name}"),
                    None => name.clone(),
                };
                out.push(LibrarySymbol {
                    name,
                    qualified_name: qn.clone(),
                    kind: if pkg.is_standard {
                        "standard library package".to_string()
                    } else if pkg.is_library {
                        "library package".to_string()
                    } else {
                        "package".to_string()
                    },
                    doc: extract_doc(pkg.body.as_deref()),
                    span_start: m.span.start as usize,
                    span_end: m.span.end as usize,
                    normative_uuid: normative_library_uuid(&qn, is_kerml),
                });
                if let Some(body) = &pkg.body {
                    collect_symbols_from_members(body, Some(&qn), is_kerml, depth + 1, out);
                }
            }
            MemberKind::Definition(def) => {
                if let Some(n) = def.id.name.as_ref().or(def.id.short_name.as_ref()) {
                    let qn = match scope {
                        Some(s) => format!("{s}::{}", n.value),
                        None => n.value.clone(),
                    };
                    out.push(LibrarySymbol {
                        name: n.value.clone(),
                        qualified_name: qn.clone(),
                        kind: def_kind_label(def.kind).to_string(),
                        doc: extract_doc(def.body.as_deref()),
                        span_start: m.span.start as usize,
                        span_end: m.span.end as usize,
                        normative_uuid: normative_library_uuid(&qn, is_kerml),
                    });
                }
            }
            MemberKind::Usage(usage) => {
                if let Some(n) = usage
                    .declaration
                    .id
                    .name
                    .as_ref()
                    .or(usage.declaration.id.short_name.as_ref())
                {
                    let qn = match scope {
                        Some(s) => format!("{s}::{}", n.value),
                        None => n.value.clone(),
                    };
                    out.push(LibrarySymbol {
                        name: n.value.clone(),
                        qualified_name: qn.clone(),
                        kind: usage_kind_label(usage.kind).to_string(),
                        doc: extract_doc(usage.body.as_deref()),
                        span_start: m.span.start as usize,
                        span_end: m.span.end as usize,
                        normative_uuid: normative_library_uuid(&qn, is_kerml),
                    });
                }
            }
            MemberKind::Alias(a) => {
                if let Some(n) = a.id.name.as_ref().or(a.id.short_name.as_ref()) {
                    let qn = match scope {
                        Some(s) => format!("{s}::{}", n.value),
                        None => n.value.clone(),
                    };
                    out.push(LibrarySymbol {
                        name: n.value.clone(),
                        qualified_name: qn.clone(),
                        kind: "alias".to_string(),
                        doc: None,
                        span_start: m.span.start as usize,
                        span_end: m.span.end as usize,
                        normative_uuid: normative_library_uuid(&qn, is_kerml),
                    });
                }
            }
            _ => {}
        }
    }
}

/// Parses a single standard or external library file on demand to list its symbols
/// with documentation, source span, and OMG §9.1 normative UUID v5.
pub fn parse_library_symbols(
    rel_path: &str,
    source: &str,
    category: LibraryCategory,
) -> Vec<LibrarySymbol> {
    let is_kerml = category.is_kerml() || rel_path.ends_with(".kerml");
    let parsed = if is_kerml {
        parse_kerml_source(source)
    } else {
        parse_source(source)
    };
    let mut out = Vec::new();
    collect_symbols_from_members(&parsed.unit.members, None, is_kerml, 0, &mut out);
    out
}
