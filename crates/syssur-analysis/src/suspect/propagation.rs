use super::*;

#[derive(Clone, Debug)]
pub(crate) struct RawTraceEdge {
    pub(super) kind: SuspectLinkKind,
    pub(super) upstream_id: ElementId,
    pub(super) downstream_id: ElementId,
    pub(super) file: String,
    pub(super) span: Span,
}

pub(crate) fn collect_trace_edges(graph: &DefinitionGraph) -> Vec<RawTraceEdge> {
    let mut edges = Vec::new();
    let mut seen = BTreeSet::new();

    for tl in &graph.trace_links {
        if tl.span.file.is_empty() {
            continue;
        }
        let kind = match tl.kind {
            RelationshipKind::Satisfy => SuspectLinkKind::Satisfy,
            RelationshipKind::Verify => SuspectLinkKind::Verify,
            _ => continue,
        };
        let upstream_id = resolve_existing_element_id(graph, None, tl.requirement.as_str())
            .unwrap_or_else(|| tl.requirement.clone());
        // Skip View -> Viewpoint satisfactions unless they refer to a real requirement.
        let is_viewpoint = graph
            .generic_elements
            .get(&upstream_id)
            .is_some_and(|e| matches!(e.kind, SysmlElementKind::Viewpoint));
        if is_viewpoint && !graph.requirements.contains_key(&upstream_id) {
            continue;
        }
        let upstream_scope = upstream_id
            .as_str()
            .rsplit_once("::")
            .map(|(p, _)| ElementId::new(p));
        let downstream_id = resolve_existing_element_id(graph, upstream_scope.as_ref(), &tl.target)
            .unwrap_or_else(|| {
                let norm = tl.target.replace('.', "::");
                match upstream_scope {
                    Some(ref scope)
                        if !norm.contains("::") || !norm.starts_with(scope.as_str()) =>
                    {
                        ElementId::new(format!("{}::{norm}", scope.as_str()))
                    }
                    _ => ElementId::new(norm),
                }
            });
        if upstream_id == downstream_id {
            continue;
        }
        let key = (
            kind,
            upstream_id.as_str().to_string(),
            downstream_id.as_str().to_string(),
        );
        if seen.insert(key) {
            edges.push(RawTraceEdge {
                kind,
                upstream_id,
                downstream_id,
                file: tl.span.file.clone(),
                span: tl.span.clone(),
            });
        }
    }

    for conn in &graph.connections {
        if conn.span.file.is_empty() {
            continue;
        }
        let (kind, up_raw, down_raw) = match conn.kind {
            RelationshipKind::Derivation => (
                SuspectLinkKind::Derive,
                conn.source_path.as_str(),
                conn.target_path.as_str(),
            ),
            // In `#refinement dependency client to supplier;`, supplier is the abstract element being refined (upstream)
            // and client is the detailed refining element (downstream).
            RelationshipKind::Refinement => (
                SuspectLinkKind::Refine,
                conn.target_path.as_str(),
                conn.source_path.as_str(),
            ),
            _ => continue,
        };
        let upstream_id = resolve_existing_element_id(graph, Some(&conn.owner_scope), up_raw)
            .unwrap_or_else(|| ElementId::new(up_raw.replace('.', "::")));
        let downstream_id = resolve_existing_element_id(graph, Some(&conn.owner_scope), down_raw)
            .unwrap_or_else(|| ElementId::new(down_raw.replace('.', "::")));
        if upstream_id == downstream_id {
            continue;
        }
        let key = (
            kind,
            upstream_id.as_str().to_string(),
            downstream_id.as_str().to_string(),
        );
        if seen.insert(key) {
            edges.push(RawTraceEdge {
                kind,
                upstream_id,
                downstream_id,
                file: conn.span.file.clone(),
                span: conn.span.clone(),
            });
        }
    }

    edges
}

pub(crate) fn extract_baselines(graph: &DefinitionGraph) -> BTreeMap<ElementId, BaselineRecord> {
    let mut map = BTreeMap::new();
    for ann in &graph.metadata_annotations {
        let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if tail != "SuspectBaseline" {
            continue;
        }
        let Some(fp) = ann
            .properties
            .get("fingerprint")
            .map(|s| clean_value_token(s))
        else {
            continue;
        };
        if fp.is_empty() {
            continue;
        }
        let target = resolve_existing_element_id(graph, None, ann.target.as_str())
            .unwrap_or_else(|| ann.target.clone());
        map.insert(
            target.clone(),
            BaselineRecord {
                target,
                fingerprint: fp,
                snapshot: ann
                    .properties
                    .get("baselineSummary")
                    .or_else(|| ann.properties.get("snapshot"))
                    .map(|s| clean_value_token(s))
                    .unwrap_or_default(),
                baselined_at: ann
                    .properties
                    .get("baselinedAt")
                    .map(|s| clean_value_token(s))
                    .unwrap_or_default(),
                baselined_by: ann
                    .properties
                    .get("baselinedBy")
                    .map(|s| clean_value_token(s))
                    .unwrap_or_default(),
                span: ann.span.clone(),
            },
        );
    }
    map
}

pub(crate) fn extract_link_reviews(graph: &DefinitionGraph) -> Vec<LinkReviewRecord> {
    let mut reviews = Vec::new();
    for ann in &graph.metadata_annotations {
        let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if tail != "LinkReview" {
            continue;
        }
        let source = ann
            .properties
            .get("upstreamSource")
            .or_else(|| ann.properties.get("source"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let kind = ann
            .properties
            .get("linkKind")
            .or_else(|| ann.properties.get("kind"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let verified_fingerprint = ann
            .properties
            .get("verifiedFingerprint")
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        if source.is_empty() || verified_fingerprint.is_empty() {
            continue;
        }
        let target = resolve_existing_element_id(graph, None, ann.target.as_str())
            .unwrap_or_else(|| ann.target.clone());
        reviews.push(LinkReviewRecord {
            source,
            kind,
            verified_fingerprint,
            reviewer: ann
                .properties
                .get("reviewer")
                .map(|s| clean_value_token(s))
                .unwrap_or_default(),
            reviewed_at: ann
                .properties
                .get("reviewedAt")
                .map(|s| clean_value_token(s))
                .unwrap_or_default(),
            rationale: ann
                .properties
                .get("rationale")
                .map(|s| clean_value_token(s))
                .unwrap_or_default(),
            target,
            span: ann.span.clone(),
        });
    }
    reviews
}

pub(crate) fn matching_review<'a>(
    reviews: &'a [LinkReviewRecord],
    edge: &RawTraceEdge,
) -> Option<&'a LinkReviewRecord> {
    let up_qn = edge.upstream_id.as_str();
    let up_short = edge.upstream_id.short_name();
    let kind_lbl = edge.kind.label();
    reviews.iter().rfind(|r| {
        let target_matches = r.target == edge.downstream_id
            || r.target.short_name() == edge.downstream_id.short_name()
            || edge
                .downstream_id
                .as_str()
                .starts_with(&format!("{}::", r.target.as_str()));
        let src_matches = r.source == up_qn
            || r.source == up_short
            || r.source.rsplit("::").next() == Some(up_short);
        let kind_matches = r.kind.is_empty() || r.kind.eq_ignore_ascii_case(kind_lbl);
        target_matches && src_matches && kind_matches
    })
}

pub(crate) fn compute_field_diffs(
    before_snapshot: &str,
    after_fields: &BTreeMap<String, String>,
) -> Vec<FieldDiff> {
    let before_fields = decode_snapshot_summary(before_snapshot);
    let mut keys = BTreeSet::new();
    for k in before_fields.keys() {
        keys.insert(k.clone());
    }
    for k in after_fields.keys() {
        keys.insert(k.clone());
    }
    let mut diffs = Vec::new();
    for k in keys {
        let b = before_fields.get(&k).cloned().unwrap_or_default();
        let a = after_fields.get(&k).cloned().unwrap_or_default();
        if b != a {
            diffs.push(FieldDiff {
                field: k,
                before: b,
                after: a,
            });
        }
    }
    diffs
}

/// Evaluates all `Satisfy`, `Verify`, `Refine`, and `Derive` links for direct drift
/// and transitive cascading impacts.
pub fn analyze_suspect_links(graph: &DefinitionGraph) -> SuspectReport {
    let edges = collect_trace_edges(graph);
    if edges.is_empty() {
        return SuspectReport::default();
    }
    let baselines = extract_baselines(graph);
    let reviews = extract_link_reviews(graph);

    let mut snapshots: BTreeMap<ElementId, SemanticSnapshot> = BTreeMap::new();
    for e in &edges {
        snapshots
            .entry(e.upstream_id.clone())
            .or_insert_with(|| compute_element_snapshot(graph, &e.upstream_id));
        snapshots
            .entry(e.downstream_id.clone())
            .or_insert_with(|| compute_element_snapshot(graph, &e.downstream_id));
    }

    // 1. Identify direct drift / direct suspect links
    let mut outgoing: BTreeMap<ElementId, Vec<usize>> = BTreeMap::new();
    for (idx, edge) in edges.iter().enumerate() {
        outgoing
            .entry(edge.upstream_id.clone())
            .or_default()
            .push(idx);
    }

    let mut link_statuses = Vec::with_capacity(edges.len());
    let mut link_hops = vec![1usize; edges.len()];
    let mut link_roots: Vec<Option<ElementId>> = vec![None; edges.len()];
    let mut link_paths: Vec<Vec<String>> = vec![Vec::new(); edges.len()];
    let mut direct_diffs: Vec<Vec<FieldDiff>> = vec![Vec::new(); edges.len()];

    // BFS queue of (drifted_element, root_cause_id, hop_depth, path_names)
    let mut queue: VecDeque<(ElementId, ElementId, usize, Vec<String>)> = VecDeque::new();
    let mut best_transitive_hop: BTreeMap<ElementId, usize> = BTreeMap::new();

    for (idx, edge) in edges.iter().enumerate() {
        let up_snap = &snapshots[&edge.upstream_id];
        let base_opt = baselines.get(&edge.upstream_id);
        let rev_opt = matching_review(&reviews, edge);

        let status = match base_opt {
            None => SuspectStatus::Unbaselined,
            Some(base) => {
                if base.fingerprint == up_snap.fingerprint
                    || rev_opt.is_some_and(|r| r.verified_fingerprint == up_snap.fingerprint)
                {
                    SuspectStatus::Clean
                } else {
                    direct_diffs[idx] = compute_field_diffs(&base.snapshot, &up_snap.fields);
                    link_roots[idx] = Some(edge.upstream_id.clone());
                    link_paths[idx] = vec![
                        edge.upstream_id.short_name().to_string(),
                        format!(
                            "{} ({})",
                            edge.downstream_id.short_name(),
                            edge.kind.label()
                        ),
                    ];
                    queue.push_back((
                        edge.downstream_id.clone(),
                        edge.upstream_id.clone(),
                        1,
                        link_paths[idx].clone(),
                    ));
                    best_transitive_hop.insert(edge.downstream_id.clone(), 1);
                    SuspectStatus::DirectSuspect
                }
            }
        };
        link_statuses.push(status);
    }

    // 2. Transitive BFS propagation through downstream links
    while let Some((cur_elem, root_id, depth, path)) = queue.pop_front() {
        let Some(out_indices) = outgoing.get(&cur_elem) else {
            continue;
        };
        for &idx in out_indices {
            let edge = &edges[idx];
            if link_statuses[idx] == SuspectStatus::DirectSuspect {
                continue;
            }
            let up_snap = &snapshots[&edge.upstream_id];
            // If this specific downstream link was already reviewed for the current upstream fingerprint
            // AND was not superseded by a deeper hop, check if acknowledged:
            let next_depth = depth + 1;
            let already_better = best_transitive_hop
                .get(&edge.downstream_id)
                .is_some_and(|&d| d <= next_depth);
            if link_statuses[idx] == SuspectStatus::TransitiveSuspect
                && link_hops[idx] <= next_depth
            {
                continue;
            }
            let acked_for_root = matching_review(&reviews, edge).is_some_and(|r| {
                r.verified_fingerprint
                    == format!("{}::{}", up_snap.fingerprint, root_id.short_name())
            });
            if acked_for_root {
                continue;
            }
            link_statuses[idx] = SuspectStatus::TransitiveSuspect;
            link_hops[idx] = next_depth;
            link_roots[idx] = Some(root_id.clone());
            let mut next_path = path.clone();
            next_path.push(format!(
                "{} ({})",
                edge.downstream_id.short_name(),
                edge.kind.label()
            ));
            link_paths[idx] = next_path.clone();

            if !already_better {
                best_transitive_hop.insert(edge.downstream_id.clone(), next_depth);
                queue.push_back((
                    edge.downstream_id.clone(),
                    root_id.clone(),
                    next_depth,
                    next_path,
                ));
            }
        }
    }

    // 3. Assemble final report
    let mut report = SuspectReport::default();
    for (idx, edge) in edges.into_iter().enumerate() {
        let status = link_statuses[idx];
        match status {
            SuspectStatus::DirectSuspect => report.direct_suspect_count += 1,
            SuspectStatus::TransitiveSuspect => report.transitive_suspect_count += 1,
            SuspectStatus::Unbaselined => report.unbaselined_count += 1,
            SuspectStatus::Clean => report.clean_count += 1,
        }
        if status.is_suspect() {
            let entry = report
                .impacted_elements
                .entry(edge.downstream_id.clone())
                .or_insert(status);
            if status.severity_rank() > entry.severity_rank() {
                *entry = status;
            }
        }
        let up_snap = &snapshots[&edge.upstream_id];
        let baseline_fp = baselines
            .get(&edge.upstream_id)
            .map(|b| b.fingerprint.clone());
        let rev = matching_review(&reviews, &edge).cloned();
        let path = if link_paths[idx].is_empty() {
            vec![
                edge.upstream_id.short_name().to_string(),
                format!(
                    "{} ({})",
                    edge.downstream_id.short_name(),
                    edge.kind.label()
                ),
            ]
        } else {
            link_paths[idx].clone()
        };
        let id = format!(
            "{}::{}->{}",
            edge.kind.label(),
            edge.upstream_id.as_str(),
            edge.downstream_id.as_str()
        );
        report.links.push(SuspectLinkItem {
            id,
            kind: edge.kind,
            upstream_id: edge.upstream_id.clone(),
            upstream_name: edge.upstream_id.short_name().to_string(),
            downstream_id: edge.downstream_id.clone(),
            downstream_name: edge.downstream_id.short_name().to_string(),
            status,
            hops: link_hops[idx],
            root_cause_id: link_roots[idx].clone(),
            propagation_path: path,
            baseline_fingerprint: baseline_fp,
            current_fingerprint: up_snap.fingerprint.clone(),
            diffs: direct_diffs[idx].clone(),
            last_review: rev,
            file: edge.file,
            span: edge.span,
        });
    }

    report
}

/// Returns the suspect severity for a single element (`DirectSuspect` / `TransitiveSuspect`), if impacted.
pub fn element_suspect_status(graph: &DefinitionGraph, id: &ElementId) -> Option<SuspectStatus> {
    if !graph
        .metadata_annotations
        .iter()
        .any(|a| a.metaclass.rsplit("::").next() == Some("SuspectBaseline"))
    {
        return None;
    }
    let report = analyze_suspect_links(graph);
    report.impacted_elements.get(id).copied()
}

/// Emits non-intrusive `DiagnosticSeverity::Warning` lint diagnostics (`rule = "suspect-link"`)
/// for every `DirectSuspect` or `TransitiveSuspect` link. Unbaselined workspaces emit 0 warnings.
pub fn run_suspect_lint(graph: &DefinitionGraph) -> Vec<DiagnosticItem> {
    if !graph
        .metadata_annotations
        .iter()
        .any(|a| a.metaclass.rsplit("::").next() == Some("SuspectBaseline"))
    {
        return Vec::new();
    }
    let report = analyze_suspect_links(graph);
    let mut diags = Vec::new();
    for link in &report.links {
        if !link.status.is_suspect() {
            continue;
        }
        let kind_note = if link.status == SuspectStatus::DirectSuspect {
            "Direct suspect link"
        } else {
            "Transitive suspect link"
        };
        let root_note = link
            .root_cause_id
            .as_ref()
            .map(|r| format!(" (root change: {})", r.short_name()))
            .unwrap_or_default();
        diags.push(DiagnosticItem {
            severity: DiagnosticSeverity::Warning,
            message: format!(
                "{kind_note}: {} [{}] -> `{}` may be outdated{root_note}",
                link.upstream_name,
                link.kind.label(),
                link.downstream_name,
            ),
            span: link.span.clone(),
            rule: Some("suspect-link".to_string()),
            is_lint: true,
            fixes: Vec::new(),
        });
    }
    diags
}

// ---------------------------------------------------------------------------
// Deterministic In-Source Edit Planners (@SuspectBaseline & @LinkReview)
// ---------------------------------------------------------------------------
