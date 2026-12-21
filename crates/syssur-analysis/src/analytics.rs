//! Model Health & Structural Analytics engine for SysML v2 workspaces.
//!
//! Pure, deterministic, WASM-compatible analysis producing element/relationship counts,
//! complexity hotspots, untyped usages, undocumented definitions, requirement coverage,
//! 5 normalized health dimension scores (`0..=100`), a letter grade (`A+`..`F`),
//! and prioritized actionable recommendations.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    ActionNode, DefinitionGraph, DiagnosticSeverity, ElementId, PartUsage, RelationshipKind,
    StateNode, SysmlElementKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RecommendationSeverity {
    High,
    Medium,
    Low,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyticsRecommendation {
    pub severity: RecommendationSeverity,
    pub title: String,
    pub detail: String,
    pub impact: String,
    pub targets: Vec<ElementId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyticsDimensions {
    pub structure: u8,
    pub completeness: u8,
    pub complexity: u8,
    pub traceability: u8,
    pub maintainability: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementKindCounts {
    pub packages: usize,
    pub part_defs: usize,
    pub part_usages: usize,
    pub ports: usize,
    pub actions: usize,
    pub states: usize,
    pub sequences: usize,
    pub requirements: usize,
    pub use_cases: usize,
    pub constraints: usize,
    pub other: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelAnalytics {
    pub scope_label: String,
    pub total_elements: usize,
    pub total_relationships: usize,
    pub max_depth: usize,
    pub requirements_total: usize,
    pub requirements_satisfied: usize,
    pub requirements_verified: usize,
    pub requirements_orphaned: usize,
    pub complexity_hotspots: Vec<(ElementId, usize)>,
    pub untyped_usages: Vec<ElementId>,
    pub undocumented_defs: Vec<ElementId>,
    pub error_count: usize,
    pub warning_count: usize,
    pub kind_counts: ElementKindCounts,
    pub dimensions: AnalyticsDimensions,
    pub overall_score: u8,
    pub grade: String,
    pub recommendations: Vec<AnalyticsRecommendation>,
}

struct ScopeMatcher<'a> {
    prefix: Option<&'a str>,
    stdlib_pkgs: BTreeSet<&'a str>,
}

impl<'a> ScopeMatcher<'a> {
    fn new(graph: &'a DefinitionGraph, scope_prefix: Option<&'a str>) -> Self {
        let stdlib_pkgs = graph
            .packages
            .values()
            .filter(|p| p.is_library && p.is_standard)
            .map(|p| p.id.as_str())
            .collect();
        Self {
            prefix: scope_prefix.filter(|s| !s.is_empty()),
            stdlib_pkgs,
        }
    }

    fn is_stdlib(&self, id: &ElementId) -> bool {
        let s = id.as_str();
        self.stdlib_pkgs
            .iter()
            .any(|pkg| s == *pkg || s.starts_with(&format!("{pkg}::")))
    }

    fn in_scope(&self, id: &ElementId) -> bool {
        if self.is_stdlib(id) {
            return false;
        }
        match self.prefix {
            None => true,
            Some(p) => id.as_str() == p || id.as_str().starts_with(&format!("{p}::")),
        }
    }

    fn path_in_scope(&self, path: &str) -> bool {
        if path.is_empty() {
            return false;
        }
        if self
            .stdlib_pkgs
            .iter()
            .any(|pkg| path == *pkg || path.starts_with(&format!("{pkg}::")))
        {
            return false;
        }
        match self.prefix {
            None => true,
            Some(p) => path == p || path.starts_with(&format!("{p}::")),
        }
    }
}

fn id_depth(id: &ElementId) -> usize {
    id.as_str().split("::").count()
}

fn walk_part_usage(
    usage: &PartUsage,
    base_depth: usize,
    counts: &mut ElementKindCounts,
    max_depth: &mut usize,
    untyped: &mut Vec<ElementId>,
    child_load: &mut BTreeMap<ElementId, usize>,
) {
    counts.part_usages += 1;
    counts.ports += usage.ports.len();
    *max_depth = (*max_depth).max(base_depth.max(id_depth(&usage.id)));
    if usage.type_def.is_none() {
        untyped.push(usage.id.clone());
    }
    let children_n = usage.nested_parts.len() + usage.ports.len() + usage.attributes.len();
    if children_n > 0 {
        child_load
            .entry(usage.id.clone())
            .and_modify(|v| *v += children_n)
            .or_insert(children_n);
    }
    for sub in &usage.nested_parts {
        walk_part_usage(sub, base_depth + 1, counts, max_depth, untyped, child_load);
    }
}

fn walk_action(
    act: &ActionNode,
    base_depth: usize,
    counts: &mut ElementKindCounts,
    max_depth: &mut usize,
    child_load: &mut BTreeMap<ElementId, usize>,
) {
    counts.actions += 1;
    counts.ports += act.params.len();
    *max_depth = (*max_depth).max(base_depth.max(id_depth(&act.id)));
    if !act.children.is_empty() {
        child_load
            .entry(act.id.clone())
            .and_modify(|v| *v += act.children.len())
            .or_insert(act.children.len());
    }
    for child in &act.children {
        walk_action(child, base_depth + 1, counts, max_depth, child_load);
    }
}

fn walk_state(
    st: &StateNode,
    base_depth: usize,
    counts: &mut ElementKindCounts,
    max_depth: &mut usize,
    child_load: &mut BTreeMap<ElementId, usize>,
) {
    counts.states += 1;
    *max_depth = (*max_depth).max(base_depth.max(id_depth(&st.id)));
    if !st.children.is_empty() {
        child_load
            .entry(st.id.clone())
            .and_modify(|v| *v += st.children.len())
            .or_insert(st.children.len());
    }
    for child in &st.children {
        walk_state(child, base_depth + 1, counts, max_depth, child_load);
    }
}

fn bump_incident(map: &mut BTreeMap<ElementId, usize>, id: ElementId) {
    map.entry(id).and_modify(|v| *v += 1).or_insert(1);
}

fn score_grade(score: u8) -> &'static str {
    match score {
        95..=100 => "A+",
        90..=94 => "A",
        85..=89 => "B+",
        80..=84 => "B",
        75..=79 => "C+",
        70..=74 => "C",
        65..=69 => "D+",
        60..=64 => "D",
        55..=59 => "D-",
        _ => "F",
    }
}

fn pct_score(num: usize, den: usize) -> u8 {
    num.saturating_mul(100)
        .checked_div(den)
        .map_or(100, |v| v.min(100) as u8)
}

/// Computes health metrics, hotspots, scores, and actionable recommendations for `graph`
/// optionally restricted to `scope_prefix` (e.g. a package or part `ElementId`).
pub fn compute_model_analytics(
    graph: &DefinitionGraph,
    scope_prefix: Option<&str>,
) -> ModelAnalytics {
    let matcher = ScopeMatcher::new(graph, scope_prefix);
    let scope_label = scope_prefix
        .filter(|s| !s.is_empty())
        .unwrap_or("Workspace")
        .to_string();

    let mut counts = ElementKindCounts::default();
    let mut max_depth = 0usize;
    let mut untyped_usages = Vec::new();
    let mut undocumented_defs = Vec::new();
    let mut child_load: BTreeMap<ElementId, usize> = BTreeMap::new();
    let mut link_load: BTreeMap<ElementId, usize> = BTreeMap::new();
    let mut total_relationships = 0usize;

    for pkg in graph.packages.values() {
        if !matcher.in_scope(&pkg.id) {
            continue;
        }
        counts.packages += 1;
        max_depth = max_depth.max(id_depth(&pkg.id));
        total_relationships += pkg.import_entries.len();
    }

    for pd in graph.part_defs.values() {
        if !matcher.in_scope(&pd.id) {
            continue;
        }
        counts.part_defs += 1;
        counts.ports += pd.ports.len();
        max_depth = max_depth.max(id_depth(&pd.id));
        if pd.doc.as_deref().is_none_or(|d| d.trim().is_empty()) {
            undocumented_defs.push(pd.id.clone());
        }
        let load = pd.parts.len() + pd.ports.len() + pd.attribute_usages.len();
        if load > 0 {
            child_load.insert(pd.id.clone(), load);
        }
        total_relationships += pd.specializes.len();
        for sp in &pd.specializes {
            bump_incident(&mut link_load, pd.id.clone());
            bump_incident(&mut link_load, sp.clone());
        }
        for part in &pd.parts {
            walk_part_usage(
                part,
                id_depth(&pd.id) + 1,
                &mut counts,
                &mut max_depth,
                &mut untyped_usages,
                &mut child_load,
            );
            if let Some(ref td) = part.type_def {
                total_relationships += 1;
                bump_incident(&mut link_load, part.id.clone());
                bump_incident(&mut link_load, td.clone());
            }
        }
    }

    for part in graph.top_level_parts.values() {
        if !matcher.in_scope(&part.id) {
            continue;
        }
        walk_part_usage(
            part,
            id_depth(&part.id),
            &mut counts,
            &mut max_depth,
            &mut untyped_usages,
            &mut child_load,
        );
        if let Some(ref td) = part.type_def {
            total_relationships += 1;
            bump_incident(&mut link_load, part.id.clone());
            bump_incident(&mut link_load, td.clone());
        }
    }

    for act in graph.actions.values() {
        if !matcher.in_scope(&act.id) {
            continue;
        }
        walk_action(
            act,
            id_depth(&act.id),
            &mut counts,
            &mut max_depth,
            &mut child_load,
        );
    }

    for st in graph.states.values() {
        if !matcher.in_scope(&st.id) {
            continue;
        }
        walk_state(
            st,
            id_depth(&st.id),
            &mut counts,
            &mut max_depth,
            &mut child_load,
        );
    }

    for seq in graph.sequences.values() {
        if !matcher.in_scope(&seq.id) {
            continue;
        }
        counts.sequences += 1;
        max_depth = max_depth.max(id_depth(&seq.id));
        total_relationships += seq.messages.len();
    }

    let mut req_ids_in_scope: BTreeSet<ElementId> = BTreeSet::new();
    for req in graph.requirements.values() {
        if !matcher.in_scope(&req.id) {
            continue;
        }
        counts.requirements += 1;
        req_ids_in_scope.insert(req.id.clone());
        max_depth = max_depth.max(id_depth(&req.id));
        if req.doc.as_deref().is_none_or(|d| d.trim().is_empty()) {
            undocumented_defs.push(req.id.clone());
        }
    }

    for elem in graph.generic_elements.values() {
        if !matcher.in_scope(&elem.id) {
            continue;
        }
        max_depth = max_depth.max(id_depth(&elem.id));
        match elem.kind {
            SysmlElementKind::UseCase
            | SysmlElementKind::IncludeUseCase
            | SysmlElementKind::Case
            | SysmlElementKind::Actor => counts.use_cases += 1,
            SysmlElementKind::Constraint
            | SysmlElementKind::AssertConstraint
            | SysmlElementKind::Calc => counts.constraints += 1,
            _ => counts.other += 1,
        }
        total_relationships += elem.specializes.len();
        if elem.type_ref.is_some() {
            total_relationships += 1;
        }
    }

    for conn in &graph.connections {
        if matcher.in_scope(&conn.owner_scope)
            || matcher.path_in_scope(&conn.source_path)
            || matcher.path_in_scope(&conn.target_path)
        {
            total_relationships += 1;
            let src = ElementId::new(conn.source_path.split('.').next().unwrap_or(""));
            let dst = ElementId::new(conn.target_path.split('.').next().unwrap_or(""));
            if !src.as_str().is_empty() {
                bump_incident(&mut link_load, src);
            }
            if !dst.as_str().is_empty() {
                bump_incident(&mut link_load, dst);
            }
        }
    }

    let mut satisfied_reqs: BTreeSet<ElementId> = BTreeSet::new();
    let mut verified_reqs: BTreeSet<ElementId> = BTreeSet::new();
    let mut linked_reqs: BTreeSet<ElementId> = BTreeSet::new();

    for tl in &graph.trace_links {
        let req_match = req_ids_in_scope.contains(&tl.requirement)
            || req_ids_in_scope
                .iter()
                .any(|rid| rid.short_name() == tl.requirement.short_name());
        if matcher.in_scope(&tl.requirement) || matcher.path_in_scope(&tl.target) || req_match {
            total_relationships += 1;
            bump_incident(&mut link_load, tl.requirement.clone());
        }
        let resolved_req = if req_ids_in_scope.contains(&tl.requirement) {
            Some(tl.requirement.clone())
        } else {
            req_ids_in_scope
                .iter()
                .find(|rid| rid.short_name() == tl.requirement.short_name())
                .cloned()
        };
        if let Some(rid) = resolved_req {
            match tl.kind {
                RelationshipKind::Satisfy if !tl.is_negated => {
                    satisfied_reqs.insert(rid.clone());
                    linked_reqs.insert(rid);
                }
                RelationshipKind::Verify => {
                    verified_reqs.insert(rid.clone());
                    linked_reqs.insert(rid);
                }
                RelationshipKind::Derivation | RelationshipKind::Refinement => {
                    linked_reqs.insert(rid);
                }
                _ => {}
            }
        }
    }

    let requirements_total = req_ids_in_scope.len();
    let requirements_satisfied = satisfied_reqs.len();
    let requirements_verified = verified_reqs.len();
    let requirements_orphaned = requirements_total.saturating_sub(linked_reqs.len());

    // Complexity hotspots: >10 direct children/members OR >8 incident links
    let mut hotspot_map: BTreeMap<ElementId, usize> = BTreeMap::new();
    for (id, load) in &child_load {
        if *load > 10 {
            hotspot_map.insert(id.clone(), *load);
        }
    }
    for (id, load) in &link_load {
        if *load > 8 && matcher.in_scope(id) {
            hotspot_map
                .entry(id.clone())
                .and_modify(|v| *v = (*v).max(*load))
                .or_insert(*load);
        }
    }
    let mut complexity_hotspots: Vec<(ElementId, usize)> = hotspot_map.into_iter().collect();
    complexity_hotspots.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    for d in &graph.diagnostics {
        match d.severity {
            DiagnosticSeverity::Error => error_count += 1,
            DiagnosticSeverity::Warning => warning_count += 1,
            _ => {}
        }
    }

    let total_elements = counts.packages
        + counts.part_defs
        + counts.part_usages
        + counts.ports
        + counts.actions
        + counts.states
        + counts.sequences
        + counts.requirements
        + counts.use_cases
        + counts.constraints
        + counts.other;

    let dimensions = compute_dimensions(&DimensionInputs {
        counts: &counts,
        total_elements,
        max_depth,
        requirements_total,
        requirements_satisfied,
        requirements_verified,
        untyped_usages: &untyped_usages,
        undocumented_defs: &undocumented_defs,
        complexity_hotspots: &complexity_hotspots,
        error_count,
        warning_count,
    });

    let overall_score = ((u16::from(dimensions.structure) * 20
        + u16::from(dimensions.completeness) * 20
        + u16::from(dimensions.complexity) * 20
        + u16::from(dimensions.traceability) * 25
        + u16::from(dimensions.maintainability) * 15)
        / 100) as u8;

    let recommendations = build_recommendations(&RecommendationInputs {
        requirements_total,
        requirements_satisfied,
        requirements_orphaned,
        req_ids: &req_ids_in_scope,
        linked_reqs: &linked_reqs,
        satisfied_reqs: &satisfied_reqs,
        hotspots: &complexity_hotspots,
        untyped: &untyped_usages,
        undoc: &undocumented_defs,
        error_count,
        warning_count,
    });

    ModelAnalytics {
        scope_label,
        total_elements,
        total_relationships,
        max_depth,
        requirements_total,
        requirements_satisfied,
        requirements_verified,
        requirements_orphaned,
        complexity_hotspots,
        untyped_usages,
        undocumented_defs,
        error_count,
        warning_count,
        kind_counts: counts,
        dimensions,
        overall_score,
        grade: score_grade(overall_score).to_string(),
        recommendations,
    }
}

struct DimensionInputs<'a> {
    counts: &'a ElementKindCounts,
    total_elements: usize,
    max_depth: usize,
    requirements_total: usize,
    requirements_satisfied: usize,
    requirements_verified: usize,
    untyped_usages: &'a [ElementId],
    undocumented_defs: &'a [ElementId],
    complexity_hotspots: &'a [(ElementId, usize)],
    error_count: usize,
    warning_count: usize,
}

fn compute_dimensions(inp: &DimensionInputs<'_>) -> AnalyticsDimensions {
    let counts = inp.counts;
    let total_elements = inp.total_elements;
    let max_depth = inp.max_depth;
    let requirements_total = inp.requirements_total;
    let requirements_satisfied = inp.requirements_satisfied;
    let requirements_verified = inp.requirements_verified;
    let untyped_usages = inp.untyped_usages;
    let undocumented_defs = inp.undocumented_defs;
    let complexity_hotspots = inp.complexity_hotspots;
    let error_count = inp.error_count;
    let warning_count = inp.warning_count;
    if total_elements == 0 {
        return AnalyticsDimensions {
            structure: 100,
            completeness: 100,
            complexity: 100,
            traceability: 100,
            maintainability: 100,
        };
    }

    let depth_penalty = max_depth.saturating_sub(5).saturating_mul(10) as u8;
    let pkg_bonus = if counts.packages > 0 { 0 } else { 15u8 };
    let structure = 100u8
        .saturating_sub(depth_penalty)
        .saturating_sub(pkg_bonus);

    let typed_part = counts.part_usages.saturating_sub(untyped_usages.len());
    let typing_pct = pct_score(typed_part, counts.part_usages);
    let defs_total = counts.part_defs + counts.requirements;
    let doc_pct = pct_score(
        defs_total.saturating_sub(undocumented_defs.len()),
        defs_total,
    );
    let completeness = ((u16::from(typing_pct) * 65 + u16::from(doc_pct) * 35) / 100) as u8;

    let hotspot_penalty = (complexity_hotspots.len().saturating_mul(14)).min(85) as u8;
    let complexity = 100u8.saturating_sub(hotspot_penalty);

    let traceability = if requirements_total == 0 {
        100
    } else {
        let sat_pct = pct_score(requirements_satisfied, requirements_total);
        let ver_pct = pct_score(requirements_verified, requirements_total);
        ((u16::from(sat_pct) * 60 + u16::from(ver_pct) * 40) / 100) as u8
    };

    let diag_penalty = (error_count.saturating_mul(15) + warning_count.saturating_mul(4)).min(70);
    let maint_raw = ((u16::from(doc_pct) * 45
        + u16::from(complexity) * 35
        + u16::from(100u8.saturating_sub(diag_penalty as u8)) * 20)
        / 100) as u8;

    AnalyticsDimensions {
        structure,
        completeness,
        complexity,
        traceability,
        maintainability: maint_raw,
    }
}

struct RecommendationInputs<'a> {
    requirements_total: usize,
    requirements_satisfied: usize,
    requirements_orphaned: usize,
    req_ids: &'a BTreeSet<ElementId>,
    linked_reqs: &'a BTreeSet<ElementId>,
    satisfied_reqs: &'a BTreeSet<ElementId>,
    hotspots: &'a [(ElementId, usize)],
    untyped: &'a [ElementId],
    undoc: &'a [ElementId],
    error_count: usize,
    warning_count: usize,
}

fn build_recommendations(inp: &RecommendationInputs<'_>) -> Vec<AnalyticsRecommendation> {
    let requirements_total = inp.requirements_total;
    let requirements_satisfied = inp.requirements_satisfied;
    let requirements_orphaned = inp.requirements_orphaned;
    let req_ids = inp.req_ids;
    let linked_reqs = inp.linked_reqs;
    let satisfied_reqs = inp.satisfied_reqs;
    let hotspots = inp.hotspots;
    let untyped = inp.untyped;
    let undoc = inp.undoc;
    let error_count = inp.error_count;
    let warning_count = inp.warning_count;
    let mut recs = Vec::new();

    if error_count > 0 {
        recs.push(AnalyticsRecommendation {
            severity: RecommendationSeverity::High,
            title: "Resolve model errors".to_string(),
            detail: format!("{error_count} error diagnostic(s) reported across the workspace."),
            impact: "Restores semantic validity and reliable simulation/export.".to_string(),
            targets: Vec::new(),
        });
    }

    if !hotspots.is_empty() {
        recs.push(AnalyticsRecommendation {
            severity: RecommendationSeverity::High,
            title: "Refactor complex elements".to_string(),
            detail: format!(
                "{} element(s) exceed recommended child or link thresholds.",
                hotspots.len()
            ),
            impact: "Improves maintainability and reduces diagram clutter.".to_string(),
            targets: hotspots.iter().take(12).map(|(id, _)| id.clone()).collect(),
        });
    }

    if requirements_orphaned > 0 {
        let targets: Vec<ElementId> = req_ids
            .iter()
            .filter(|id| !linked_reqs.contains(*id))
            .take(12)
            .cloned()
            .collect();
        recs.push(AnalyticsRecommendation {
            severity: RecommendationSeverity::High,
            title: "Trace orphaned requirements".to_string(),
            detail: format!(
                "{requirements_orphaned} of {requirements_total} requirement(s) have no satisfy, verify, derive, or refine link."
            ),
            impact: "Ensures complete requirement coverage.".to_string(),
            targets,
        });
    }

    if requirements_total > 0 && requirements_satisfied * 100 < requirements_total * 80 {
        let pct = pct_score(requirements_satisfied, requirements_total);
        let targets: Vec<ElementId> = req_ids
            .iter()
            .filter(|id| !satisfied_reqs.contains(*id))
            .take(12)
            .cloned()
            .collect();
        recs.push(AnalyticsRecommendation {
            severity: RecommendationSeverity::Medium,
            title: "Increase requirement satisfaction".to_string(),
            detail: format!("Only {pct}% of requirements are satisfied by design elements."),
            impact: "Improves requirement coverage visibility.".to_string(),
            targets,
        });
    }

    if !untyped.is_empty() {
        recs.push(AnalyticsRecommendation {
            severity: RecommendationSeverity::Medium,
            title: "Type untyped part usages".to_string(),
            detail: format!(
                "{} part usage(s) do not reference a part definition.",
                untyped.len()
            ),
            impact: "Strengthens reuse and interface consistency.".to_string(),
            targets: untyped.iter().take(12).cloned().collect(),
        });
    }

    if !undoc.is_empty() {
        recs.push(AnalyticsRecommendation {
            severity: RecommendationSeverity::Low,
            title: "Document definitions and requirements".to_string(),
            detail: format!("{} definition(s) lack a doc comment.", undoc.len()),
            impact: "Improves readability and generated documentation quality.".to_string(),
            targets: undoc.iter().take(12).cloned().collect(),
        });
    }

    if warning_count > 0 {
        recs.push(AnalyticsRecommendation {
            severity: RecommendationSeverity::Low,
            title: "Review model warnings".to_string(),
            detail: format!("{warning_count} warning diagnostic(s) active in workspace."),
            impact: "Keeps modeling hygiene clean across teams.".to_string(),
            targets: Vec::new(),
        });
    }

    recs.sort_by_key(|r| r.severity);
    recs
}

/// Formats model analytics as a readable Markdown report.
pub fn format_analytics_markdown(a: &ModelAnalytics) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Model Analytics — {}\n\n", a.scope_label));
    out.push_str(&format!(
        "- **Overall Score:** {}% (**{}**)\n",
        a.overall_score, a.grade
    ));
    out.push_str(&format!("- **Total Elements:** {}\n", a.total_elements));
    out.push_str(&format!(
        "- **Total Relationships:** {}\n",
        a.total_relationships
    ));
    out.push_str(&format!("- **Max Depth:** {}\n", a.max_depth));
    out.push_str(&format!(
        "- **Requirements:** {} total ({} satisfied, {} verified, {} orphaned)\n",
        a.requirements_total,
        a.requirements_satisfied,
        a.requirements_verified,
        a.requirements_orphaned
    ));
    out.push_str(&format!(
        "- **Complexity Hotspots:** {}\n",
        a.complexity_hotspots.len()
    ));
    out.push_str(&format!(
        "- **Diagnostics:** {} error(s), {} warning(s)\n\n",
        a.error_count, a.warning_count
    ));

    out.push_str("## Dimensions\n\n");
    out.push_str("| Dimension | Score |\n|---|---:|\n");
    out.push_str(&format!("| Structure | {} |\n", a.dimensions.structure));
    out.push_str(&format!(
        "| Completeness | {} |\n",
        a.dimensions.completeness
    ));
    out.push_str(&format!("| Complexity | {} |\n", a.dimensions.complexity));
    out.push_str(&format!(
        "| Traceability | {} |\n",
        a.dimensions.traceability
    ));
    out.push_str(&format!(
        "| Maintainability | {} |\n\n",
        a.dimensions.maintainability
    ));

    if !a.recommendations.is_empty() {
        out.push_str("## Recommendations\n\n");
        for r in &a.recommendations {
            out.push_str(&format!(
                "- **[{:?}] {}** — {} *({})*\n",
                r.severity, r.title, r.detail, r.impact
            ));
        }
    }
    out
}

/// Formats model analytics as pretty-printed JSON.
pub fn format_analytics_json(a: &ModelAnalytics) -> String {
    serde_json::to_string_pretty(a).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::{PackageNode, PartDef, RequirementNode, Span, TraceLink};

    #[test]
    fn empty_graph_scores_perfect_with_no_recommendations() {
        let graph = DefinitionGraph::default();
        let a = compute_model_analytics(&graph, None);
        assert_eq!(a.total_elements, 0);
        assert_eq!(a.overall_score, 100);
        assert_eq!(a.grade, "A+");
        assert!(a.recommendations.is_empty());
        assert!(format_analytics_markdown(&a).contains("Overall Score"));
        assert!(format_analytics_json(&a).contains("\"overall_score\": 100"));
    }

    #[test]
    fn detects_hotspots_orphaned_reqs_untyped_usages_and_scope_filtering() {
        let mut graph = DefinitionGraph::default();
        let pkg_a = ElementId::new("PkgA");
        graph.packages.insert(
            pkg_a.clone(),
            PackageNode {
                id: pkg_a.clone(),
                name: "PkgA".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let big_def_id = ElementId::new("PkgA::BigHub");
        let sub_parts: Vec<PartUsage> = (0..12)
            .map(|i| PartUsage {
                id: ElementId::new(format!("PkgA::BigHub::p{i}")),
                name: format!("p{i}"),
                type_def: None,
                multiplicity: None,
                origin: syssur_model::FeatureOrigin::Owned,
                ports: vec![],
                nested_parts: vec![],
                attributes: vec![],
                owned_features: vec![],
                doc: None,
                span: Span::default(),
            })
            .collect();
        graph.part_defs.insert(
            big_def_id.clone(),
            PartDef {
                id: big_def_id.clone(),
                name: "BigHub".into(),
                specializes: vec![],
                ports: vec![],
                parts: sub_parts,
                attributes: vec![],
                attribute_usages: vec![],
                owned_features: vec![],
                doc: None,
                span: Span::default(),
            },
        );

        let r1 = ElementId::new("PkgA::ReqSat");
        let r2 = ElementId::new("PkgA::ReqOrphan");
        for (id, name) in [(&r1, "ReqSat"), (&r2, "ReqOrphan")] {
            graph.requirements.insert(
                id.clone(),
                RequirementNode {
                    id: id.clone(),
                    short_id: None,
                    name: name.into(),
                    type_def: None,
                    subject: None,
                    attributes: vec![],
                    assume_constraints: vec![],
                    require_constraints: vec![],
                    actors: vec![],
                    stakeholders: vec![],
                    framed_concerns: vec![],
                    children: vec![],
                    doc: None,
                    is_usage: true,
                    span: Span::default(),
                },
            );
        }
        graph.trace_links.push(TraceLink {
            kind: RelationshipKind::Satisfy,
            requirement: r1.clone(),
            target: "PkgA::BigHub".into(),
            is_asserted: true,
            is_negated: false,
            span: Span::default(),
        });

        // Out-of-scope package
        let pkg_b = ElementId::new("PkgB");
        graph.packages.insert(
            pkg_b.clone(),
            PackageNode {
                id: pkg_b.clone(),
                name: "PkgB".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );

        let scoped = compute_model_analytics(&graph, Some("PkgA"));
        assert_eq!(scoped.scope_label, "PkgA");
        assert_eq!(scoped.kind_counts.packages, 1);
        assert_eq!(scoped.requirements_total, 2);
        assert_eq!(scoped.requirements_satisfied, 1);
        assert_eq!(scoped.requirements_orphaned, 1);
        assert_eq!(scoped.untyped_usages.len(), 12);
        assert_eq!(scoped.undocumented_defs.len(), 3);
        assert_eq!(scoped.complexity_hotspots.len(), 1);
        assert_eq!(scoped.complexity_hotspots[0].0, big_def_id);
        assert!(scoped.overall_score < 85);
        assert!(scoped
            .recommendations
            .iter()
            .any(|r| r.title.contains("complex")));
        assert!(scoped
            .recommendations
            .iter()
            .any(|r| r.title.contains("orphaned")));
    }
}
