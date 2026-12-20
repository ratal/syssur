use super::*;

// ---------------------------------------------------------------------------
// Active Lint & Quick-Fix Integration
// ---------------------------------------------------------------------------

/// Runs active uniqueness control (`req-duplicate-id` Error + Quick-Fix) and optional
/// informational quality/numbering rules (`req-missing-id`, `req-ambiguous-text`).
pub fn run_req_engineering_lint(
    graph: &DefinitionGraph,
    files: &BTreeMap<String, String>,
    include_info: bool,
) -> Vec<DiagnosticItem> {
    let report = analyze_requirements(graph);
    let mut diags = Vec::new();

    for item in &report.items {
        let Some(req) = graph.requirements.get(&item.id) else {
            continue;
        };
        let src = files.get(&item.file).map(String::as_str);

        if item.id_status == IdUniquenessStatus::Duplicate {
            if let Some(ref next_id) = item.suggested_id {
                let mut fixes = Vec::new();
                if let Some(text) = src {
                    if let Some(te) = plan_single_short_id_edit(&item.file, text, req, next_id) {
                        fixes.push(DiagnosticFix {
                            label: format!("Renumber duplicate to <'{next_id}'>"),
                            deletes: false,
                            semantic: false,
                            edits: vec![te],
                        });
                    }
                }
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: format!(
                        "Duplicate requirement ID <'{}'> on `{}` (must be unique across workspace)",
                        item.short_id.as_deref().unwrap_or(""),
                        item.name
                    ),
                    span: item.span.clone(),
                    rule: Some("req-duplicate-id".to_string()),
                    is_lint: true,
                    fixes,
                });
            }
        }

        if include_info && item.id_status == IdUniquenessStatus::Missing {
            if let Some(ref next_id) = item.suggested_id {
                let mut fixes = Vec::new();
                if let Some(text) = src {
                    if let Some(te) = plan_single_short_id_edit(&item.file, text, req, next_id) {
                        fixes.push(DiagnosticFix {
                            label: format!("Assign ID <'{next_id}'>"),
                            deletes: false,
                            semantic: false,
                            edits: vec![te],
                        });
                    }
                }
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Info,
                    message: format!(
                        "Requirement `{}` has no short ID (suggested: <'{next_id}'>)",
                        item.name
                    ),
                    span: item.span.clone(),
                    rule: Some("req-missing-id".to_string()),
                    is_lint: true,
                    fixes,
                });
            }
        }

        if include_info {
            let amb_terms: Vec<&str> = item
                .findings
                .iter()
                .filter(|f| f.kind == QualityFindingKind::AmbiguousTerm)
                .filter_map(|f| f.matched_text.as_deref())
                .collect();
            if !amb_terms.is_empty() {
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Info,
                    message: format!(
                        "Requirement `{}` contains ambiguous INCOSE term(s): {} (quality {}/100)",
                        item.name,
                        amb_terms.join(", "),
                        item.quality_score
                    ),
                    span: item.span.clone(),
                    rule: Some("req-ambiguous-text".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }
    }

    diags
}

// ---------------------------------------------------------------------------
// Deterministic In-Source Edit Planners (Undo/Redo Friendly)
// ---------------------------------------------------------------------------

pub(crate) fn plan_single_short_id_edit(
    file: &str,
    src: &str,
    req: &RequirementNode,
    new_id: &str,
) -> Option<DiagnosticTextEdit> {
    let start = req.span.start.min(src.len());
    let end = req.span.end.min(src.len());
    if start >= end {
        return None;
    }
    let slice = &src[start..end];
    let header_end = slice.find(['{', ';']).unwrap_or(slice.len());
    let header = &slice[..header_end];

    // If an existing `<...>` short_id exists in the header, replace it in place.
    if let (Some(open), Some(close)) = (header.find('<'), header.find('>')) {
        if close > open {
            return Some(DiagnosticTextEdit {
                file: file.to_string(),
                start: start + open,
                end: start + close + 1,
                replacement: format!("<'{new_id}'>"),
            });
        }
    }

    // Otherwise insert `<'new_id'> ` right after `requirement` (and optional `def`).
    let req_kw_pos = header.find("requirement")?;
    let mut pos = req_kw_pos + "requirement".len();
    while pos < header.len() && header.as_bytes()[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if header[pos..].starts_with("def")
        && header[pos + 3..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
    {
        pos += 3;
        while pos < header.len() && header.as_bytes()[pos].is_ascii_whitespace() {
            pos += 1;
        }
    }
    Some(DiagnosticTextEdit {
        file: file.to_string(),
        start: start + pos,
        end: start + pos,
        replacement: format!("<'{new_id}'> "),
    })
}

pub(crate) fn apply_diag_edits(
    files: &BTreeMap<String, String>,
    edits: Vec<DiagnosticTextEdit>,
) -> BTreeMap<String, String> {
    let mut per_file: BTreeMap<String, Vec<DiagnosticTextEdit>> = BTreeMap::new();
    for e in edits {
        per_file.entry(e.file.clone()).or_default().push(e);
    }
    let mut updated = BTreeMap::new();
    for (file, mut list) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        list.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
        let mut out = src.clone();
        let mut last_start = usize::MAX;
        for e in list {
            if e.end > out.len() || e.start > e.end || e.end > last_start {
                continue;
            }
            out.replace_range(e.start..e.end, &e.replacement);
            last_start = e.start;
        }
        if out != *src {
            updated.insert(file, out);
        }
    }
    updated
}

/// Assigns unique IDs ONLY to requirements that have no `short_id` (preserves all existing IDs).
pub fn plan_assign_missing_ids(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
) -> BTreeMap<String, String> {
    let report = analyze_requirements(graph);
    let mut edits = Vec::new();
    for item in &report.items {
        if item.id_status != IdUniquenessStatus::Missing {
            continue;
        }
        let Some(ref next_id) = item.suggested_id else {
            continue;
        };
        let Some(req) = graph.requirements.get(&item.id) else {
            continue;
        };
        let Some(src) = files.get(&item.file) else {
            continue;
        };
        if let Some(te) = plan_single_short_id_edit(&item.file, src, req, next_id) {
            edits.push(te);
        }
    }
    apply_diag_edits(files, edits)
}

/// Preserves the first occurrence of each duplicated `short_id` and renumbers subsequent duplicates.
pub fn plan_fix_duplicate_ids(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
) -> BTreeMap<String, String> {
    let report = analyze_requirements(graph);
    let mut edits = Vec::new();
    for item in &report.items {
        if item.id_status != IdUniquenessStatus::Duplicate {
            continue;
        }
        let Some(ref next_id) = item.suggested_id else {
            continue;
        };
        let Some(req) = graph.requirements.get(&item.id) else {
            continue;
        };
        let Some(src) = files.get(&item.file) else {
            continue;
        };
        if let Some(te) = plan_single_short_id_edit(&item.file, src, req, next_id) {
            edits.push(te);
        }
    }
    apply_diag_edits(files, edits)
}

/// Inserts a new `@GlossaryTerm` annotation into `pkg_id` (ensuring `Requirements::Engineering::*` import).
pub fn plan_add_glossary_term(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    pkg_id: &ElementId,
    entry: &GlossaryEntry,
) -> BTreeMap<String, String> {
    let Some(pkg) = graph
        .packages
        .get(pkg_id)
        .or_else(|| graph.packages.values().next())
    else {
        return BTreeMap::new();
    };
    let file = &pkg.span.file;
    let Some(src) = files.get(file) else {
        return BTreeMap::new();
    };
    let start = pkg.span.start.min(src.len());
    let end = pkg.span.end.min(src.len());
    let Some(brace_rel) = src[start..end].find('{') else {
        return BTreeMap::new();
    };
    let insert_pos = start + brace_rel + 1;
    let outer_indent = line_indent_at(src, start);
    let indent = format!("{outer_indent}    ");

    let mut lines = Vec::new();
    if !src.contains("RequirementsEngineering") {
        lines.push(format!(
            "{indent}private import RequirementsEngineering::*;"
        ));
    }
    let mut block = format!(
        "{indent}@GlossaryTerm {{\n{indent}    termName = \"{}\";\n",
        escape_str(&entry.term)
    );
    if !entry.aliases.is_empty() {
        block.push_str(&format!(
            "{indent}    aliases = \"{}\";\n",
            escape_str(&entry.aliases.join(", "))
        ));
    }
    if !entry.definition.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    termDefinition = \"{}\";\n",
            escape_str(entry.definition.trim())
        ));
    }
    if !entry.binds_to.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    bindsTo = \"{}\";\n",
            escape_str(entry.binds_to.trim())
        ));
    }
    if !entry.unit.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    unitSymbol = \"{}\";\n",
            escape_str(entry.unit.trim())
        ));
    }
    if !entry.category.trim().is_empty() {
        block.push_str(&format!(
            "{indent}    category = \"{}\";\n",
            escape_str(entry.category.trim())
        ));
    }
    block.push_str(&format!("{indent}}}"));
    lines.push(block);

    let edit = DiagnosticTextEdit {
        file: file.clone(),
        start: insert_pos,
        end: insert_pos,
        replacement: format!("\n{}", lines.join("\n")),
    };
    apply_diag_edits(files, vec![edit])
}

/// Inserts a synthesized `require constraint { ... }` snippet cleanly inside `req_id`.
pub fn plan_insert_formalized_constraint(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    req_id: &ElementId,
    suggestion: &FormalizationSuggestion,
) -> BTreeMap<String, String> {
    let Some(req) = graph.requirements.get(req_id) else {
        return BTreeMap::new();
    };
    let file = &req.span.file;
    let Some(src) = files.get(file) else {
        return BTreeMap::new();
    };
    let start = req.span.start.min(src.len());
    let end = req.span.end.min(src.len());
    if start >= end {
        return BTreeMap::new();
    }
    let slice = &src[start..end];
    let outer_indent = line_indent_at(src, start);
    let inner_indent = format!("{outer_indent}    ");
    let indented_snippet = suggestion
        .sysml_snippet
        .lines()
        .map(|l| format!("{inner_indent}{l}"))
        .collect::<Vec<_>>()
        .join("\n");

    let edit = if let Some(rel_close) = slice.rfind('}') {
        let pos = start + rel_close;
        let needs_nl = !src[..pos].ends_with('\n');
        let prefix = if needs_nl { "\n" } else { "" };
        DiagnosticTextEdit {
            file: file.clone(),
            start: pos,
            end: pos,
            replacement: format!("{prefix}{indented_snippet}\n{outer_indent}"),
        }
    } else if let Some(rel_semi) = slice.rfind(';') {
        let pos = start + rel_semi;
        DiagnosticTextEdit {
            file: file.clone(),
            start: pos,
            end: pos + 1,
            replacement: format!(" {{\n{indented_snippet}\n{outer_indent}}}"),
        }
    } else {
        return BTreeMap::new();
    };

    apply_diag_edits(files, vec![edit])
}

pub(crate) fn line_indent_at(src: &str, byte_offset: usize) -> String {
    let safe = byte_offset.min(src.len());
    let line_start = src[..safe].rfind('\n').map_or(0, |i| i + 1);
    src[line_start..safe]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

pub(crate) fn escape_str(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "'")
        .replace(['\n', '\r'], " ")
}
