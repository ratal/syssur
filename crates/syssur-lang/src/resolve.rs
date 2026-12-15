use crate::extract::views::infer_standard_view_kind;
use crate::interchange;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use syssur_model::{
    DefinitionGraph, ElementId, FilterExpr, MetadataAnnotation, PartUsage, SemanticMetadataDef,
    SysmlElement, SysmlElementKind, ViewDef, ViewFilter, ViewKind,
};

fn has_prefix_segment(full: &str, prefix: &str) -> bool {
    full == prefix
        || (full.len() > prefix.len() + 2
            && full.starts_with(prefix)
            && full[prefix.len()..].starts_with("::"))
}

fn has_suffix_segment(full: &str, suffix: &str) -> bool {
    full.len() > suffix.len() + 2
        && full.ends_with(suffix)
        && full[..full.len() - suffix.len()].ends_with("::")
}

pub(crate) fn populate_element_uuids(graph: &mut DefinitionGraph) {
    let std_pkg_prefixes: Vec<&str> = graph
        .packages
        .values()
        .filter(|p| p.is_standard && p.is_library)
        .map(|p| p.id.as_str())
        .collect();

    let is_in_std_pkg = |id: &ElementId| -> bool {
        std_pkg_prefixes
            .iter()
            .any(|p| has_prefix_segment(id.as_str(), p))
    };

    let total = graph.packages.len()
        + graph.part_defs.len()
        + graph.port_defs.len()
        + graph.top_level_parts.len()
        + graph.actions.len()
        + graph.states.len()
        + graph.sequences.len()
        + graph.requirements.len()
        + graph.views.len()
        + graph.generic_elements.len()
        + graph.trade_studies.len()
        + graph.geometry_items.len();
    let mut ids: Vec<(ElementId, bool, bool)> = Vec::with_capacity(total);

    for (id, p) in &graph.packages {
        ids.push((
            id.clone(),
            p.is_standard && p.is_library,
            p.span.file.ends_with(".kerml"),
        ));
    }
    for (id, d) in &graph.part_defs {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            d.span.file.ends_with(".kerml"),
        ));
    }
    for (id, d) in &graph.port_defs {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            d.span.file.ends_with(".kerml"),
        ));
    }
    for (id, p) in &graph.top_level_parts {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            p.span.file.ends_with(".kerml"),
        ));
    }
    for (id, a) in &graph.actions {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            a.span.file.ends_with(".kerml"),
        ));
    }
    for (id, s) in &graph.states {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            s.span.file.ends_with(".kerml"),
        ));
    }
    for (id, seq) in &graph.sequences {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            seq.span.file.ends_with(".kerml"),
        ));
    }
    for (id, r) in &graph.requirements {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            r.span.file.ends_with(".kerml"),
        ));
    }
    for (id, v) in &graph.views {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            v.span.file.ends_with(".kerml"),
        ));
    }
    for (id, g) in &graph.generic_elements {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            g.span.file.ends_with(".kerml"),
        ));
    }
    for (id, ts) in &graph.trade_studies {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            ts.span.file.ends_with(".kerml"),
        ));
    }
    for (id, gi) in &graph.geometry_items {
        ids.push((
            id.clone(),
            is_in_std_pkg(id),
            gi.span.file.ends_with(".kerml"),
        ));
    }

    for (id, is_std, is_kerml) in ids {
        graph
            .element_uuids
            .entry(id.clone())
            .or_insert_with(|| interchange::normative_element_uuid(id.as_str(), is_std, is_kerml));
    }
}

pub(crate) fn resolve_inherited_view_kinds(graph: &mut DefinitionGraph) {
    let mut views_by_short: HashMap<&str, ElementId> = HashMap::with_capacity(graph.views.len());
    for v in graph.views.values() {
        views_by_short
            .entry(v.name.as_str())
            .or_insert_with(|| v.id.clone());
        views_by_short
            .entry(v.id.short_name())
            .or_insert_with(|| v.id.clone());
    }

    fn find_base_view_id(
        views: &BTreeMap<ElementId, ViewDef>,
        views_by_short: &HashMap<&str, ElementId>,
        view_id: &ElementId,
        base: &ElementId,
    ) -> Option<ElementId> {
        if views.contains_key(base) {
            return Some(base.clone());
        }
        let short = base.short_name();
        if let Some((prefix, _)) = view_id.as_str().rsplit_once("::") {
            let sibling = ElementId::new(format!("{prefix}::{short}"));
            if views.contains_key(&sibling) {
                return Some(sibling);
            }
        }
        views_by_short.get(short).cloned()
    }

    struct ResolvedViewAttrs {
        kind: Option<ViewKind>,
        filters: Vec<String>,
        filter_exprs: Vec<FilterExpr>,
        rendering: Option<String>,
    }

    fn resolve_single_pass(
        views: &BTreeMap<ElementId, ViewDef>,
        views_by_short: &HashMap<&str, ElementId>,
        view_id: &ElementId,
        visited: &mut BTreeSet<ElementId>,
    ) -> ResolvedViewAttrs {
        if !visited.insert(view_id.clone()) {
            return ResolvedViewAttrs {
                kind: None,
                filters: Vec::new(),
                filter_exprs: Vec::new(),
                rendering: None,
            };
        }
        let Some(view) = views.get(view_id) else {
            return ResolvedViewAttrs {
                kind: None,
                filters: Vec::new(),
                filter_exprs: Vec::new(),
                rendering: None,
            };
        };

        let mut kind = view.base_views.iter().find_map(infer_standard_view_kind);
        let mut rendering = view.rendering.clone();
        let mut filters = Vec::new();
        let mut filter_exprs = Vec::new();

        for base in &view.base_views {
            if let Some(tid) = find_base_view_id(views, views_by_short, view_id, base) {
                let sub = resolve_single_pass(views, views_by_short, &tid, visited);
                if kind.is_none() {
                    kind = sub.kind;
                }
                if rendering.is_none() {
                    rendering = sub.rendering;
                }
                for f in sub.filters {
                    if !filters.contains(&f) {
                        filters.push(f);
                    }
                }
                for expr in sub.filter_exprs {
                    if !filter_exprs.contains(&expr) {
                        filter_exprs.push(expr);
                    }
                }
            }
        }
        visited.remove(view_id);

        for f in &view.element_filters {
            if !filters.contains(f) {
                filters.push(f.clone());
            }
        }
        for expr in &view.filter_exprs {
            if !filter_exprs.contains(expr) {
                filter_exprs.push(expr.clone());
            }
        }

        ResolvedViewAttrs {
            kind,
            filters,
            filter_exprs,
            rendering,
        }
    }

    let ids: Vec<ElementId> = graph.views.keys().cloned().collect();
    let mut updates = Vec::with_capacity(ids.len());
    for id in ids {
        let mut visited = BTreeSet::new();
        updates.push((
            id.clone(),
            resolve_single_pass(&graph.views, &views_by_short, &id, &mut visited),
        ));
    }

    for (id, resolved) in updates {
        if let Some(v) = graph.views.get_mut(&id) {
            if let Some(kind) = resolved.kind {
                v.kind = kind;
            }
            if !resolved.filters.is_empty() {
                v.element_filters = resolved.filters;
            }
            if !resolved.filter_exprs.is_empty() {
                v.filter_exprs = resolved.filter_exprs;
            }
            if v.rendering.is_none() {
                v.rendering = resolved.rendering;
            }
            if resolved.kind.is_none() && v.kind == ViewKind::General {
                if let Some(render_short) = v
                    .rendering
                    .as_deref()
                    .map(|r| r.rsplit("::").next().unwrap_or(r))
                {
                    if render_short.eq_ignore_ascii_case("asInterconnectionDiagram") {
                        v.kind = ViewKind::Interconnection;
                    } else if render_short.eq_ignore_ascii_case("asElementTable") {
                        v.kind = ViewKind::Grid;
                    }
                }
            }
        }
    }
}

pub(crate) fn resolve_semantic_metadata_extensions(graph: &mut DefinitionGraph) {
    if graph.semantic_metadata_defs.is_empty() {
        return;
    }
    let defs: Vec<SemanticMetadataDef> = graph.semantic_metadata_defs.values().cloned().collect();
    let mut def_by_kw: HashMap<String, usize> = HashMap::with_capacity(defs.len() * 3);
    for (idx, def) in defs.iter().enumerate() {
        def_by_kw
            .entry(def.name.to_ascii_lowercase())
            .or_insert(idx);
        if let Some(ref short) = def.short_name {
            def_by_kw.entry(short.to_ascii_lowercase()).or_insert(idx);
        }
        def_by_kw
            .entry(def.id.short_name().to_ascii_lowercase())
            .or_insert(idx);
    }

    for elem in graph.generic_elements.values_mut() {
        let keywords: Vec<String> = if !elem.custom_keywords.is_empty() {
            elem.custom_keywords.clone()
        } else if let Some(kw) = &elem.custom_keyword {
            vec![kw.clone()]
        } else {
            continue;
        };
        for kw in &keywords {
            let Some(&def_idx) = def_by_kw.get(&kw.to_ascii_lowercase()) else {
                continue;
            };
            let def = &defs[def_idx];
            if elem.kind != SysmlElementKind::Metadata {
                if let Some(kind) = def.inferred_kind {
                    elem.kind = kind;
                }
            }
            if let Some(base) = &def.base_type {
                let base_id = ElementId::new(base.as_str());
                if !elem
                    .specializes
                    .iter()
                    .any(|s| s == &base_id || s.short_name() == base_id.short_name())
                {
                    elem.specializes.push(base_id);
                }
            }
        }
    }
}

fn sysml_element_metaclass(elem: &SysmlElement) -> &'static str {
    match (elem.kind, elem.is_def) {
        (SysmlElementKind::Attribute, true) => "AttributeDefinition",
        (SysmlElementKind::Attribute, false) => "AttributeUsage",
        (SysmlElementKind::Enum, true) => "EnumerationDefinition",
        (SysmlElementKind::Enum, false) => "EnumerationUsage",
        (SysmlElementKind::Item, true) => "ItemDefinition",
        (SysmlElementKind::Item, false) => "ItemUsage",
        (SysmlElementKind::Occurrence, true) => "OccurrenceDefinition",
        (SysmlElementKind::Occurrence, false) => "OccurrenceUsage",
        (SysmlElementKind::Connection, true) => "ConnectionDefinition",
        (SysmlElementKind::Connection, false) => "ConnectionUsage",
        (SysmlElementKind::Interface, true) => "InterfaceDefinition",
        (SysmlElementKind::Interface, false) => "InterfaceUsage",
        (SysmlElementKind::Allocation, true) => "AllocationDefinition",
        (SysmlElementKind::Allocation, false) => "AllocationUsage",
        (SysmlElementKind::Flow, true) => "FlowConnectionDefinition",
        (SysmlElementKind::Flow, false) => "FlowConnectionUsage",
        (SysmlElementKind::Constraint, true) => "ConstraintDefinition",
        (SysmlElementKind::Constraint, false) => "ConstraintUsage",
        (SysmlElementKind::Concern, true) => "ConcernDefinition",
        (SysmlElementKind::Concern, false) => "ConcernUsage",
        (SysmlElementKind::Calc, true) => "CalculationDefinition",
        (SysmlElementKind::Calc, false) => "CalculationUsage",
        (SysmlElementKind::Case, true) => "CaseDefinition",
        (SysmlElementKind::Case, false) => "CaseUsage",
        (SysmlElementKind::UseCase, true) => "UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "UseCaseUsage",
        (SysmlElementKind::AnalysisCase, true) => "AnalysisCaseDefinition",
        (SysmlElementKind::AnalysisCase, false) => "AnalysisCaseUsage",
        (SysmlElementKind::VerificationCase, true) => "VerificationCaseDefinition",
        (SysmlElementKind::VerificationCase, false) => "VerificationCaseUsage",
        (SysmlElementKind::Viewpoint, true) => "ViewpointDefinition",
        (SysmlElementKind::Viewpoint, false) => "ViewpointUsage",
        (SysmlElementKind::Rendering, true) => "RenderingDefinition",
        (SysmlElementKind::Rendering, false) => "RenderingUsage",
        (SysmlElementKind::Metadata, true) => "MetadataDefinition",
        (SysmlElementKind::Metadata, false) => "MetadataUsage",
        _ => "Usage",
    }
}

fn collect_part_candidates(part: &PartUsage, out: &mut Vec<(ElementId, &'static str)>) {
    out.push((part.id.clone(), "PartUsage"));
    for nested in &part.nested_parts {
        collect_part_candidates(nested, out);
    }
}

fn annotations_matching_id<'a>(
    annotations: &'a [MetadataAnnotation],
    ann_by_short: &HashMap<&str, Vec<usize>>,
    id: &ElementId,
) -> Vec<&'a MetadataAnnotation> {
    let raw = id.as_str();
    let base_raw = raw.split('#').next().unwrap_or(raw);
    let short = id.short_name();
    let base_short = short.split('#').next().unwrap_or(short);
    let Some(indices) = ann_by_short.get(base_short) else {
        return Vec::new();
    };
    indices
        .iter()
        .map(|&idx| &annotations[idx])
        .filter(|a| {
            let t = a.target.as_str();
            t == base_raw
                || t == base_short
                || has_suffix_segment(base_raw, t)
                || has_suffix_segment(t, base_short)
        })
        .collect()
}

pub(crate) fn materialize_filtered_package_members(graph: &mut DefinitionGraph) {
    let has_any_filter = graph.packages.values().any(|p| {
        !p.filter_exprs.is_empty() || p.import_entries.iter().any(|i| !i.filter_exprs.is_empty())
    });
    if !has_any_filter {
        return;
    }

    let mut candidates: Vec<(ElementId, &'static str)> = Vec::new();
    for pd in graph.part_defs.values() {
        candidates.push((pd.id.clone(), "PartDefinition"));
        for p in &pd.parts {
            collect_part_candidates(p, &mut candidates);
        }
    }
    for pd in graph.port_defs.values() {
        candidates.push((pd.id.clone(), "PortDefinition"));
    }
    for p in graph.top_level_parts.values() {
        collect_part_candidates(p, &mut candidates);
    }
    for a in graph.actions.values() {
        candidates.push((
            a.id.clone(),
            if a.is_def {
                "ActionDefinition"
            } else {
                "ActionUsage"
            },
        ));
    }
    for s in graph.states.values() {
        candidates.push((
            s.id.clone(),
            if s.is_def {
                "StateDefinition"
            } else {
                "StateUsage"
            },
        ));
    }
    for seq in graph.sequences.values() {
        candidates.push((
            seq.id.clone(),
            if seq.is_def {
                "OccurrenceDefinition"
            } else {
                "OccurrenceUsage"
            },
        ));
    }
    for r in graph.requirements.values() {
        candidates.push((
            r.id.clone(),
            if r.is_usage {
                "RequirementUsage"
            } else {
                "RequirementDefinition"
            },
        ));
    }
    for v in graph.views.values() {
        candidates.push((
            v.id.clone(),
            if v.is_usage {
                "ViewUsage"
            } else {
                "ViewDefinition"
            },
        ));
    }
    for ts in graph.trade_studies.values() {
        candidates.push((ts.id.clone(), "AnalysisCaseUsage"));
    }
    for g in graph.generic_elements.values() {
        if matches!(g.kind, SysmlElementKind::Filter) {
            continue;
        }
        candidates.push((g.id.clone(), sysml_element_metaclass(g)));
    }

    let mut ann_by_short: HashMap<&str, Vec<usize>> =
        HashMap::with_capacity(graph.metadata_annotations.len());
    for (idx, ann) in graph.metadata_annotations.iter().enumerate() {
        let short = ann.target.short_name();
        ann_by_short.entry(short).or_default().push(idx);
    }

    let cand_anns: Vec<Vec<&MetadataAnnotation>> = candidates
        .iter()
        .map(|(cand_id, _)| {
            annotations_matching_id(&graph.metadata_annotations, &ann_by_short, cand_id)
        })
        .collect();

    let pkg_ids: Vec<ElementId> = graph.packages.keys().cloned().collect();
    let mut pkg_updates: Vec<(ElementId, Vec<ElementId>)> = Vec::new();
    for pkg_id in pkg_ids {
        let Some(pkg) = graph.packages.get(&pkg_id) else {
            continue;
        };
        let has_pkg_filter = !pkg.filter_exprs.is_empty();
        let has_imp_filter = pkg
            .import_entries
            .iter()
            .any(|i| !i.filter_exprs.is_empty());
        if !has_pkg_filter && !has_imp_filter {
            continue;
        }

        let imp_matchers: Vec<(ViewFilter, &[FilterExpr])> = pkg
            .import_entries
            .iter()
            .filter(|imp| has_pkg_filter || !imp.filter_exprs.is_empty())
            .map(|imp| {
                let mut pat = imp.target.clone();
                if imp.is_recursive {
                    pat.push_str("::**");
                } else if imp.is_namespace {
                    pat.push_str("::*");
                }
                (
                    ViewFilter {
                        expose_patterns: vec![pat],
                        ..ViewFilter::default()
                    },
                    imp.filter_exprs.as_slice(),
                )
            })
            .collect();

        let pkg_str = pkg_id.as_str();
        let mut matched: BTreeSet<ElementId> = BTreeSet::new();

        for ((cand_id, metaclass), anns) in candidates.iter().zip(cand_anns.iter()) {
            let pkg_ok = !has_pkg_filter
                || pkg
                    .filter_exprs
                    .iter()
                    .all(|expr| expr.evaluate_in_graph(graph, Some(metaclass), anns));

            if !pkg_ok {
                continue;
            }

            let is_owned = cand_id.as_str().starts_with(pkg_str)
                && cand_id.as_str()[pkg_str.len()..].starts_with("::");
            let matches_import = imp_matchers.iter().any(|(matcher, exprs)| {
                matcher.matches_element(cand_id)
                    && exprs
                        .iter()
                        .all(|expr| expr.evaluate_in_graph(graph, Some(metaclass), anns))
            });

            if matches_import || (is_owned && has_pkg_filter) {
                matched.insert(cand_id.clone());
            }
        }

        pkg_updates.push((pkg_id, matched.into_iter().collect()));
    }

    for (pkg_id, members) in pkg_updates {
        if let Some(pkg_mut) = graph.packages.get_mut(&pkg_id) {
            pkg_mut.filtered_members = members;
        }
    }
}
