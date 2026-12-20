use super::*;

#[derive(Clone, Debug)]
pub(crate) struct SpanEdit {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) replacement: String,
}

pub(crate) fn find_element_span(graph: &DefinitionGraph, id: &ElementId) -> Option<Span> {
    let resolved =
        resolve_existing_element_id(graph, None, id.as_str()).unwrap_or_else(|| id.clone());
    let mut cur = Some(resolved.as_str());
    while let Some(cand_str) = cur {
        let cand = ElementId::new(cand_str);
        if let Some(r) = graph.requirements.get(&cand) {
            return Some(r.span.clone());
        }
        if let Some(d) = graph.part_defs.get(&cand) {
            return Some(d.span.clone());
        }
        if let Some(p) = find_part_usage_by_id(graph, &cand) {
            return Some(p.span.clone());
        }
        if let Some(a) = find_action_by_id(graph, &cand) {
            return Some(a.span.clone());
        }
        if let Some(s) = find_state_by_id(graph, &cand) {
            return Some(s.span.clone());
        }
        if let Some(e) = graph.generic_elements.get(&cand) {
            return Some(e.span.clone());
        }
        cur = cand_str.rsplit_once("::").map(|(parent, _)| parent);
    }
    None
}

pub(crate) fn find_existing_annotation<'a>(
    anns: &'a [MetadataAnnotation],
    metaclass_tail: &str,
    target: &ElementId,
) -> Option<&'a MetadataAnnotation> {
    anns.iter().find(|a| {
        a.metaclass.rsplit("::").next() == Some(metaclass_tail)
            && (a.target == *target || a.target.short_name() == target.short_name())
    })
}

pub(crate) fn build_baseline_block(
    indent: &str,
    snap: &SemanticSnapshot,
    actor: &str,
    ts: &str,
) -> String {
    let esc_snap = escape_sysml_str(&snap.summary);
    let esc_actor = escape_sysml_str(actor);
    let esc_ts = escape_sysml_str(ts);
    format!(
        "{indent}@SuspectBaseline {{\n\
         {indent}    fingerprint = \"{}\";\n\
         {indent}    baselineSummary = \"{esc_snap}\";\n\
         {indent}    baselinedAt = \"{esc_ts}\";\n\
         {indent}    baselinedBy = \"{esc_actor}\";\n\
         {indent}}}",
        snap.fingerprint
    )
}

pub(crate) fn build_review_block(
    indent: &str,
    source: &str,
    kind: &str,
    fp: &str,
    reviewer: &str,
    ts: &str,
    rationale: &str,
) -> String {
    format!(
        "{indent}@LinkReview {{\n\
         {indent}    upstreamSource = \"{}\";\n\
         {indent}    linkKind = \"{}\";\n\
         {indent}    verifiedFingerprint = \"{}\";\n\
         {indent}    reviewer = \"{}\";\n\
         {indent}    reviewedAt = \"{}\";\n\
         {indent}    rationale = \"{}\";\n\
         {indent}}}",
        escape_sysml_str(source),
        escape_sysml_str(kind),
        escape_sysml_str(fp),
        escape_sysml_str(reviewer),
        escape_sysml_str(ts),
        escape_sysml_str(rationale),
    )
}

pub(crate) fn escape_sysml_str(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "'")
        .replace(['\n', '\r'], " ")
}

pub(crate) fn line_indent_at(src: &str, byte_offset: usize) -> String {
    let safe = byte_offset.min(src.len());
    let line_start = src[..safe].rfind('\n').map_or(0, |i| i + 1);
    src[line_start..safe]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

pub(crate) fn plan_insert_inside_element(
    src: &str,
    elem_span: &Span,
    block_with_inner_indent: impl FnOnce(&str) -> String,
) -> Option<SpanEdit> {
    let start = elem_span.start.min(src.len());
    let end = elem_span.end.min(src.len());
    if start >= end {
        return None;
    }
    let slice = &src[start..end];
    let outer_indent = line_indent_at(src, start);
    let inner_indent = format!("{outer_indent}    ");
    let block = block_with_inner_indent(&inner_indent);

    // Prefer first top-level `{` or trailing `;` of this element declaration.
    if let Some(rel_brace) = slice.find('{') {
        let insert_pos = start + rel_brace + 1;
        return Some(SpanEdit {
            start: insert_pos,
            end: insert_pos,
            replacement: format!("\n{block}"),
        });
    }
    if let Some(rel_semi) = slice.rfind(';') {
        let semi_pos = start + rel_semi;
        return Some(SpanEdit {
            start: semi_pos,
            end: semi_pos + 1,
            replacement: format!(" {{\n{block}\n{outer_indent}}}"),
        });
    }
    None
}

pub(crate) fn ensure_package_import_edit(
    src: &str,
    file: &str,
    graph: &DefinitionGraph,
) -> Option<SpanEdit> {
    if src.contains("Traceability::SuspectLinks") {
        return None;
    }
    // Find first top-level package in this file
    let pkg = graph
        .packages
        .values()
        .filter(|p| p.span.file == file && !p.id.as_str().contains("::"))
        .min_by_key(|p| p.span.start)
        .or_else(|| {
            graph
                .packages
                .values()
                .filter(|p| p.span.file == file)
                .min_by_key(|p| p.span.start)
        })?;
    let start = pkg.span.start.min(src.len());
    let end = pkg.span.end.min(src.len());
    let brace_rel = src[start..end].find('{')?;
    let insert_pos = start + brace_rel + 1;
    let indent = format!("{}    ", line_indent_at(src, start));
    Some(SpanEdit {
        start: insert_pos,
        end: insert_pos,
        replacement: format!("\n{indent}private import Traceability::SuspectLinks::*;"),
    })
}

pub(crate) fn apply_span_edits(src: &str, mut edits: Vec<SpanEdit>) -> String {
    edits.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
    let mut out = src.to_string();
    let mut last_start = usize::MAX;
    for e in edits {
        if e.end > out.len() || e.start > e.end || e.end > last_start {
            continue;
        }
        out.replace_range(e.start..e.end, &e.replacement);
        last_start = e.start;
    }
    out
}

/// Plans atomic `.sysml` file edits writing or refreshing `@SuspectBaseline` annotations on all
/// upstream elements participating in `Satisfy`, `Verify`, `Refine`, or `Derive` links.
pub fn plan_baseline_edits(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    actor: &str,
    timestamp: &str,
) -> BTreeMap<String, String> {
    let edges = collect_trace_edges(graph);
    if edges.is_empty() {
        return BTreeMap::new();
    }
    let mut upstream_ids = BTreeSet::new();
    for e in &edges {
        upstream_ids.insert(e.upstream_id.clone());
    }

    let mut per_file: BTreeMap<String, Vec<SpanEdit>> = BTreeMap::new();
    for up_id in upstream_ids {
        let Some(elem_span) = find_element_span(graph, &up_id) else {
            continue;
        };
        let Some(src) = files.get(&elem_span.file) else {
            continue;
        };
        let snap = compute_element_snapshot(graph, &up_id);
        let edit = if let Some(existing) =
            find_existing_annotation(&graph.metadata_annotations, "SuspectBaseline", &up_id)
        {
            let start = existing.span.start.min(src.len());
            let end = existing.span.end.min(src.len());
            if start >= end {
                continue;
            }
            let indent = line_indent_at(src, start);
            let block = build_baseline_block(&indent, &snap, actor, timestamp);
            let trim_block = block.strip_prefix(&indent).unwrap_or(&block).to_string();
            SpanEdit {
                start,
                end,
                replacement: trim_block,
            }
        } else {
            let Some(ins) = plan_insert_inside_element(src, &elem_span, |inner| {
                build_baseline_block(inner, &snap, actor, timestamp)
            }) else {
                continue;
            };
            ins
        };
        per_file
            .entry(elem_span.file.clone())
            .or_default()
            .push(edit);
    }

    let mut result = BTreeMap::new();
    for (file, mut edits) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        if let Some(imp) = ensure_package_import_edit(src, &file, graph) {
            edits.push(imp);
        }
        let updated = apply_span_edits(src, edits);
        if updated != *src {
            result.insert(file, updated);
        }
    }
    result
}

/// Plans atomic `.sysml` file edits writing or updating `@LinkReview` annotations on the
/// downstream elements of the specified `link_ids`.
pub fn plan_acknowledge_edits(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    link_ids: &[String],
    reviewer: &str,
    timestamp: &str,
    rationale: &str,
) -> BTreeMap<String, String> {
    let report = analyze_suspect_links(graph);
    let wanted: BTreeSet<&str> = link_ids.iter().map(String::as_str).collect();
    let reviews = extract_link_reviews(graph);

    struct ReviewInsertItem {
        upstream: String,
        kind: String,
        fp: String,
    }
    let mut per_file: BTreeMap<String, Vec<SpanEdit>> = BTreeMap::new();
    let mut grouped_inserts: BTreeMap<(String, usize, usize), Vec<ReviewInsertItem>> =
        BTreeMap::new();
    for link in &report.links {
        if !wanted.contains(link.id.as_str()) {
            continue;
        }
        let fp = match link.status {
            SuspectStatus::TransitiveSuspect => {
                if let Some(ref root) = link.root_cause_id {
                    if *root != link.upstream_id {
                        format!("{}::{}", link.current_fingerprint, root.short_name())
                    } else {
                        link.current_fingerprint.clone()
                    }
                } else {
                    link.current_fingerprint.clone()
                }
            }
            _ => link.current_fingerprint.clone(),
        };

        let existing = reviews.iter().find(|r| {
            let t_match = r.target == link.downstream_id
                || link
                    .downstream_id
                    .as_str()
                    .starts_with(&format!("{}::", r.target.as_str()));
            t_match
                && (r.source == link.upstream_id.as_str()
                    || r.source == link.upstream_name
                    || r.source.rsplit("::").next() == Some(link.upstream_name.as_str()))
                && r.kind.eq_ignore_ascii_case(link.kind.label())
        });

        let Some(elem_span) = find_element_span(graph, &link.downstream_id) else {
            continue;
        };
        let file = existing
            .map(|r| r.span.file.clone())
            .unwrap_or_else(|| elem_span.file.clone());
        let Some(src) = files.get(&file) else {
            continue;
        };

        if let Some(ex) = existing {
            let start = ex.span.start.min(src.len());
            let end = ex.span.end.min(src.len());
            if start >= end {
                continue;
            }
            let indent = line_indent_at(src, start);
            let block = build_review_block(
                &indent,
                &link.upstream_name,
                link.kind.label(),
                &fp,
                reviewer,
                timestamp,
                rationale,
            );
            let trimmed = block.strip_prefix(&indent).unwrap_or(&block).to_string();
            per_file.entry(file).or_default().push(SpanEdit {
                start,
                end,
                replacement: trimmed,
            });
        } else {
            grouped_inserts
                .entry((file, elem_span.start, elem_span.end))
                .or_default()
                .push(ReviewInsertItem {
                    upstream: link.upstream_name.clone(),
                    kind: link.kind.label().to_string(),
                    fp,
                });
        }
    }

    for ((file, start, end), items) in grouped_inserts {
        let Some(src) = files.get(&file) else {
            continue;
        };
        let span = Span::new(file.clone(), start, end);
        if let Some(ins) = plan_insert_inside_element(src, &span, |inner| {
            items
                .iter()
                .map(|item| {
                    build_review_block(
                        inner,
                        &item.upstream,
                        &item.kind,
                        &item.fp,
                        reviewer,
                        timestamp,
                        rationale,
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }) {
            per_file.entry(file).or_default().push(ins);
        }
    }

    let mut result = BTreeMap::new();
    for (file, mut edits) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        if let Some(imp) = ensure_package_import_edit(src, &file, graph) {
            edits.push(imp);
        }
        let updated = apply_span_edits(src, edits);
        if updated != *src {
            result.insert(file, updated);
        }
    }
    result
}

/// Plans atomic `.sysml` edits removing `@LinkReview` annotations for `link_ids` (re-flagging for review).
pub fn plan_reflag_edits(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    link_ids: &[String],
) -> BTreeMap<String, String> {
    let report = analyze_suspect_links(graph);
    let wanted: BTreeSet<&str> = link_ids.iter().map(String::as_str).collect();
    let reviews = extract_link_reviews(graph);

    let mut per_file: BTreeMap<String, Vec<SpanEdit>> = BTreeMap::new();
    for link in &report.links {
        if !wanted.contains(link.id.as_str()) {
            continue;
        }
        let Some(ex) = reviews.iter().find(|r| {
            r.target == link.downstream_id
                && (r.source == link.upstream_id.as_str()
                    || r.source == link.upstream_name
                    || r.source.rsplit("::").next() == Some(link.upstream_name.as_str()))
                && r.kind.eq_ignore_ascii_case(link.kind.label())
        }) else {
            continue;
        };
        let Some(src) = files.get(&ex.span.file) else {
            continue;
        };
        let mut start = ex.span.start.min(src.len());
        let end = ex.span.end.min(src.len());
        if start >= end {
            continue;
        }
        // Extend backward over leading spaces on the same line + preceding newline cleanly.
        let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
        if src[line_start..start]
            .chars()
            .all(|c| c == ' ' || c == '\t')
        {
            start = if line_start > 0 { line_start - 1 } else { 0 };
        }
        per_file
            .entry(ex.span.file.clone())
            .or_default()
            .push(SpanEdit {
                start,
                end,
                replacement: String::new(),
            });
    }

    let mut result = BTreeMap::new();
    for (file, edits) in per_file {
        let Some(src) = files.get(&file) else {
            continue;
        };
        let updated = apply_span_edits(src, edits);
        if updated != *src {
            result.insert(file, updated);
        }
    }
    result
}
