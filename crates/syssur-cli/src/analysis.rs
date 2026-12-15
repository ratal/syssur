use crate::policy::{
    file_read_visibility, package_for_element_id, packages_in_file, AccessPolicy, PackageVisibility,
};
use crate::workspace::byte_offset_to_line_col;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use syssur_model::{
    DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, RelationshipKind, Span,
    VerificationStatus,
};

fn is_element_visible(policy: &dyn AccessPolicy, graph: &DefinitionGraph, id: &str) -> bool {
    match package_for_element_id(graph, id) {
        Some(pkg) => policy.can_read_package(&pkg),
        None => true,
    }
}

fn is_span_visible(policy: &dyn AccessPolicy, graph: &DefinitionGraph, span: &Span) -> bool {
    if span.file.is_empty() {
        return true;
    }
    let mut best: Option<(usize, &str)> = None;
    for pkg in graph.packages.values() {
        if pkg.span.file == span.file && pkg.span.start <= span.start && span.end <= pkg.span.end {
            let size = pkg.span.end.saturating_sub(pkg.span.start);
            if best.is_none_or(|(bsize, _)| size < bsize) {
                best = Some((size, pkg.id.as_str()));
            }
        }
    }
    if let Some((_, pkg_id)) = best {
        return policy.can_read_package(pkg_id);
    }
    file_read_visibility(policy, graph, &span.file).is_ok()
}

fn diag_line_col(files: &BTreeMap<String, String>, span: &Span) -> (usize, usize) {
    files
        .get(&span.file)
        .map(|src| byte_offset_to_line_col(src, span.start))
        .unwrap_or((1, 1))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LintEntry {
    pub severity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default)]
    pub is_lint: bool,
    pub message: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LintReport {
    pub passed: bool,
    pub error_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    #[serde(default)]
    pub hint_count: usize,
    pub diagnostics: Vec<LintEntry>,
}

pub fn lint_report(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    policy: &dyn AccessPolicy,
    deny_warnings: bool,
) -> LintReport {
    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let mut info_count = 0usize;
    let mut hint_count = 0usize;
    let mut diagnostics = Vec::new();

    for d in &graph.diagnostics {
        if !is_span_visible(policy, graph, &d.span) {
            continue;
        }
        let sev = match d.severity {
            DiagnosticSeverity::Error => {
                error_count += 1;
                "error"
            }
            DiagnosticSeverity::Warning => {
                warning_count += 1;
                "warning"
            }
            DiagnosticSeverity::Info => {
                info_count += 1;
                "info"
            }
            DiagnosticSeverity::Hint => {
                hint_count += 1;
                "hint"
            }
        };
        let (line, column) = diag_line_col(files, &d.span);
        diagnostics.push(LintEntry {
            severity: sev.to_string(),
            rule: d.rule.clone(),
            is_lint: d.is_lint,
            message: d.message.clone(),
            file: d.span.file.clone(),
            line,
            column,
        });
    }

    let passed = error_count == 0 && (!deny_warnings || warning_count == 0);
    LintReport {
        passed,
        error_count,
        warning_count,
        info_count,
        hint_count,
        diagnostics,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceLinkEntry {
    pub kind: String,
    pub requirement: String,
    pub target: String,
    pub source_package: Option<String>,
    pub target_package: Option<String>,
    pub cross_package: bool,
    pub is_asserted: bool,
    pub is_negated: bool,
    pub file: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RequirementCoverageEntry {
    pub id: String,
    pub name: String,
    pub short_id: Option<String>,
    pub satisfied: bool,
    pub verified: bool,
    pub satisfied_by: Vec<String>,
    pub verified_by: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceabilityReport {
    pub passed: bool,
    pub total_requirements: usize,
    pub satisfied_count: usize,
    pub verified_count: usize,
    pub satisfy_coverage_pct: f64,
    pub verify_coverage_pct: f64,
    pub cross_package_links: usize,
    pub uncovered_requirements: Vec<String>,
    pub requirements: Vec<RequirementCoverageEntry>,
    pub links: Vec<TraceLinkEntry>,
}

fn rel_kind_label(kind: RelationshipKind) -> &'static str {
    match kind {
        RelationshipKind::Satisfy => "satisfy",
        RelationshipKind::Verify => "verify",
        RelationshipKind::Allocate => "allocate",
        RelationshipKind::Derivation => "derivation",
        RelationshipKind::Refinement => "refinement",
        RelationshipKind::Dependency => "dependency",
        RelationshipKind::Causation => "causation",
        RelationshipKind::Expose => "expose",
        RelationshipKind::Connection => "connection",
        RelationshipKind::Interface => "interface",
        RelationshipKind::Flow => "flow",
        RelationshipKind::SuccessionFlow => "succession_flow",
        RelationshipKind::Specialization => "specialization",
        RelationshipKind::Frame => "frame",
        RelationshipKind::Import => "import",
        RelationshipKind::Binding => "binding",
        _ => "other",
    }
}

pub fn traceability_report(
    graph: &DefinitionGraph,
    policy: &dyn AccessPolicy,
    filter_kind: Option<&str>,
    min_satisfy_pct: Option<f64>,
    min_verify_pct: Option<f64>,
) -> TraceabilityReport {
    let norm_filter = filter_kind.map(|s| s.trim().to_ascii_lowercase());

    let mut links = Vec::new();
    let mut cross_package_links = 0usize;

    for link in &graph.trace_links {
        if !is_element_visible(policy, graph, link.requirement.as_str())
            || !is_element_visible(policy, graph, &link.target)
        {
            continue;
        }
        let klabel = rel_kind_label(link.kind);
        if let Some(ref f) = norm_filter {
            if klabel != f.as_str() {
                continue;
            }
        }
        let req_pkg = package_for_element_id(graph, link.requirement.as_str());
        let tgt_pkg = package_for_element_id(graph, &link.target);
        let cross_package = match (&req_pkg, &tgt_pkg) {
            (Some(a), Some(b)) => a != b,
            _ => false,
        };
        if cross_package {
            cross_package_links += 1;
        }
        links.push(TraceLinkEntry {
            kind: klabel.to_string(),
            requirement: link.requirement.as_str().to_string(),
            target: link.target.clone(),
            source_package: tgt_pkg,
            target_package: req_pkg,
            cross_package,
            is_asserted: link.is_asserted,
            is_negated: link.is_negated,
            file: link.span.file.clone(),
        });
    }

    for conn in &graph.connections {
        if !matches!(
            conn.kind,
            RelationshipKind::Allocate
                | RelationshipKind::Derivation
                | RelationshipKind::Refinement
                | RelationshipKind::Dependency
        ) {
            continue;
        }
        let klabel = rel_kind_label(conn.kind);
        if let Some(ref f) = norm_filter {
            if klabel != f.as_str() {
                continue;
            }
        }
        if !is_span_visible(policy, graph, &conn.span) {
            continue;
        }
        let src_pkg = package_for_element_id(graph, &conn.source_path)
            .or_else(|| package_for_element_id(graph, conn.owner_scope.as_str()));
        let tgt_pkg = package_for_element_id(graph, &conn.target_path)
            .or_else(|| package_for_element_id(graph, conn.owner_scope.as_str()));
        let cross_package = match (&src_pkg, &tgt_pkg) {
            (Some(a), Some(b)) => a != b,
            _ => false,
        };
        if cross_package {
            cross_package_links += 1;
        }
        links.push(TraceLinkEntry {
            kind: klabel.to_string(),
            requirement: conn.target_path.clone(),
            target: conn.source_path.clone(),
            source_package: src_pkg,
            target_package: tgt_pkg,
            cross_package,
            is_asserted: false,
            is_negated: false,
            file: conn.span.file.clone(),
        });
    }

    let mut req_entries = Vec::new();
    let mut satisfied_count = 0usize;
    let mut verified_count = 0usize;
    let mut uncovered = Vec::new();

    for req in graph.requirements.values() {
        if !req.is_usage || !is_element_visible(policy, graph, req.id.as_str()) {
            continue;
        }
        let mut satisfied_by = Vec::new();
        let mut verified_by = Vec::new();
        for tl in &graph.trace_links {
            if tl.is_negated {
                continue;
            }
            let matches_req = tl.requirement == req.id
                || tl.requirement.short_name() == req.id.short_name()
                || tl.requirement.short_name() == req.name;
            if !matches_req {
                continue;
            }
            match tl.kind {
                RelationshipKind::Satisfy => satisfied_by.push(tl.target.clone()),
                RelationshipKind::Verify => verified_by.push(tl.target.clone()),
                _ => {}
            }
        }
        let satisfied = !satisfied_by.is_empty();
        let verified = !verified_by.is_empty();
        if satisfied {
            satisfied_count += 1;
        }
        if verified {
            verified_count += 1;
        }
        if !satisfied || !verified {
            uncovered.push(req.id.as_str().to_string());
        }
        req_entries.push(RequirementCoverageEntry {
            id: req.id.as_str().to_string(),
            name: req.name.clone(),
            short_id: req.short_id.clone(),
            satisfied,
            verified,
            satisfied_by,
            verified_by,
        });
    }

    let total = req_entries.len();
    let satisfy_coverage_pct = if total == 0 {
        100.0
    } else {
        (satisfied_count as f64 * 100.0) / total as f64
    };
    let verify_coverage_pct = if total == 0 {
        100.0
    } else {
        (verified_count as f64 * 100.0) / total as f64
    };

    let pass_sat = min_satisfy_pct.is_none_or(|min| satisfy_coverage_pct + 1e-9 >= min);
    let pass_ver = min_verify_pct.is_none_or(|min| verify_coverage_pct + 1e-9 >= min);

    TraceabilityReport {
        passed: pass_sat && pass_ver,
        total_requirements: total,
        satisfied_count,
        verified_count,
        satisfy_coverage_pct,
        verify_coverage_pct,
        cross_package_links,
        uncovered_requirements: uncovered,
        requirements: req_entries,
        links,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerdictEntry {
    pub name: String,
    pub context: Option<String>,
    pub status: String,
    pub reason: Option<String>,
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerifyReport {
    pub passed: bool,
    pub total: usize,
    pub satisfied: usize,
    pub violated: usize,
    pub undecided: usize,
    pub verdicts: Vec<VerdictEntry>,
}

pub fn verify_report(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    policy: &dyn AccessPolicy,
    strict: bool,
) -> VerifyReport {
    let mut satisfied = 0usize;
    let mut violated = 0usize;
    let mut undecided = 0usize;
    let mut verdicts = Vec::new();

    for v in &graph.verdicts {
        if !is_span_visible(policy, graph, &v.span) {
            continue;
        }
        let (status, reason) = match &v.status {
            VerificationStatus::Satisfied => {
                satisfied += 1;
                ("satisfied".to_string(), None)
            }
            VerificationStatus::Violated => {
                violated += 1;
                ("violated".to_string(), None)
            }
            VerificationStatus::Undecided(r) => {
                undecided += 1;
                ("undecided".to_string(), Some(r.clone()))
            }
        };
        let (line, column) = diag_line_col(files, &v.span);
        verdicts.push(VerdictEntry {
            name: v.name.clone(),
            context: v.context.clone(),
            status,
            reason,
            file: v.span.file.clone(),
            line,
            column,
        });
    }

    let total = verdicts.len();
    let passed = violated == 0 && (!strict || undecided == 0);
    VerifyReport {
        passed,
        total,
        satisfied,
        violated,
        undecided,
        verdicts,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImpactReport {
    pub root: String,
    pub max_depth: usize,
    pub upstream: Vec<String>,
    pub downstream: Vec<String>,
    pub affected_requirements: Vec<String>,
    pub affected_views: Vec<String>,
}

fn resolve_target_id(graph: &DefinitionGraph, query: &str) -> Option<String> {
    let q = query.trim();
    let exact = ElementId::new(q);
    if graph.packages.contains_key(&exact)
        || graph.part_defs.contains_key(&exact)
        || graph.port_defs.contains_key(&exact)
        || graph.top_level_parts.contains_key(&exact)
        || graph.requirements.contains_key(&exact)
        || graph.views.contains_key(&exact)
        || graph.actions.contains_key(&exact)
        || graph.states.contains_key(&exact)
        || graph.generic_elements.contains_key(&exact)
    {
        return Some(q.to_string());
    }
    let all_ids = graph
        .part_defs
        .keys()
        .chain(graph.port_defs.keys())
        .chain(graph.top_level_parts.keys())
        .chain(graph.requirements.keys())
        .chain(graph.views.keys())
        .chain(graph.packages.keys())
        .chain(graph.actions.keys())
        .chain(graph.states.keys())
        .chain(graph.generic_elements.keys());
    for id in all_ids {
        if id.short_name() == q || id.as_str().ends_with(&format!("::{q}")) {
            return Some(id.as_str().to_string());
        }
    }
    None
}

pub fn impact_analysis(
    graph: &DefinitionGraph,
    policy: &dyn AccessPolicy,
    target: &str,
    max_depth: usize,
) -> Result<ImpactReport, String> {
    let root = resolve_target_id(graph, target)
        .ok_or_else(|| format!("Element '{target}' not found in workspace"))?;
    if !is_element_visible(policy, graph, &root) {
        return Err(format!(
            "Permission denied: element '{root}' is hidden by policy"
        ));
    }

    // Directed dependency edges: provider/dependency -> dependent
    let mut forward: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut add_edge = |provider: String, dependent: String| {
        if provider == dependent
            || !is_element_visible(policy, graph, &provider)
            || !is_element_visible(policy, graph, &dependent)
        {
            return;
        }
        forward
            .entry(provider.clone())
            .or_default()
            .insert(dependent.clone());
        reverse.entry(dependent).or_default().insert(provider);
    };

    for pd in graph.part_defs.values() {
        for sp in &pd.specializes {
            if let Some(sp_id) = resolve_target_id(graph, sp.as_str()) {
                add_edge(sp_id, pd.id.as_str().to_string());
            }
        }
        for pu in &pd.parts {
            if let Some(ref td) = pu.type_def {
                if let Some(td_id) = resolve_target_id(graph, td.as_str()) {
                    add_edge(td_id, pd.id.as_str().to_string());
                }
            }
        }
        for port in &pd.ports {
            if let Some(ref td) = port.port_def {
                if let Some(td_id) = resolve_target_id(graph, td.as_str()) {
                    add_edge(td_id, pd.id.as_str().to_string());
                }
            }
        }
    }

    for pu in graph.top_level_parts.values() {
        if let Some(ref td) = pu.type_def {
            if let Some(td_id) = resolve_target_id(graph, td.as_str()) {
                add_edge(td_id, pu.id.as_str().to_string());
            }
        }
    }

    for conn in &graph.connections {
        let src_head = conn
            .source_path
            .split('.')
            .next()
            .unwrap_or(&conn.source_path);
        let dst_head = conn
            .target_path
            .split('.')
            .next()
            .unwrap_or(&conn.target_path);
        if let (Some(src), Some(dst)) = (
            resolve_target_id(graph, src_head),
            resolve_target_id(graph, dst_head),
        ) {
            add_edge(src.clone(), dst.clone());
            if matches!(
                conn.kind,
                RelationshipKind::Connection
                    | RelationshipKind::Interface
                    | RelationshipKind::Binding
            ) {
                add_edge(dst, src);
            }
        }
    }

    for link in &graph.trace_links {
        let tgt_head = link.target.split('.').next().unwrap_or(&link.target);
        if let (Some(req_id), Some(tgt_id)) = (
            resolve_target_id(graph, link.requirement.as_str()),
            resolve_target_id(graph, tgt_head),
        ) {
            // Changing tgt affects req AND changing req affects tgt
            add_edge(tgt_id.clone(), req_id.clone());
            add_edge(req_id, tgt_id);
        }
    }

    for view in graph.views.values() {
        let vid = view.id.as_str().to_string();
        for bv in &view.base_views {
            if let Some(bid) = resolve_target_id(graph, bv.as_str()) {
                add_edge(bid, vid.clone());
            }
        }
        for pat in &view.expose_patterns {
            let base = pat.trim_end_matches("::**").trim_end_matches("::*").trim();
            if let Some(tid) = resolve_target_id(graph, base) {
                add_edge(tid, vid.clone());
            }
        }
        for vp in &view.viewpoints {
            let vp_tok = vp.split(':').next().unwrap_or(vp).trim();
            if let Some(vid_target) = resolve_target_id(graph, vp_tok) {
                add_edge(vid_target, vid.clone());
            }
        }
    }

    let bfs = |adj: &BTreeMap<String, BTreeSet<String>>| -> Vec<String> {
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        visited.insert(root.clone());
        queue.push_back((root.clone(), 0usize));
        let mut result = Vec::new();
        while let Some((cur, depth)) = queue.pop_front() {
            if depth >= max_depth {
                continue;
            }
            if let Some(neighbors) = adj.get(&cur) {
                for nxt in neighbors {
                    if visited.insert(nxt.clone()) {
                        result.push(nxt.clone());
                        queue.push_back((nxt.clone(), depth + 1));
                    }
                }
            }
        }
        result
    };

    let upstream = bfs(&reverse);
    let downstream = bfs(&forward);

    let mut all_touched = BTreeSet::new();
    all_touched.extend(upstream.iter().cloned());
    all_touched.extend(downstream.iter().cloned());

    let affected_requirements = all_touched
        .iter()
        .filter(|id| graph.requirements.contains_key(&ElementId::new(*id)))
        .cloned()
        .collect();
    let affected_views = all_touched
        .iter()
        .filter(|id| graph.views.contains_key(&ElementId::new(*id)))
        .cloned()
        .collect();

    Ok(ImpactReport {
        root,
        max_depth,
        upstream,
        downstream,
        affected_requirements,
        affected_views,
    })
}

/// Generates a public boundary-only projection for packages marked `BlackBox` by RBAC policy.
pub fn black_box_package_summary(graph: &DefinitionGraph, pkg_id: &str) -> String {
    let prefix = format!("{pkg_id}::");
    let in_pkg = |id: &ElementId| -> bool {
        let s = id.as_str();
        s == pkg_id || (s.starts_with(&prefix) && !s[prefix.len()..].contains("::"))
    };

    let mut out = format!("// [BLACK-BOX INTERFACE PROJECTION] package {pkg_id}\n");
    out.push_str(&format!("package {pkg_id} {{\n"));

    for pd in graph.part_defs.values().filter(|d| in_pkg(&d.id)) {
        let spec = if pd.specializes.is_empty() {
            String::new()
        } else {
            let bases: Vec<_> = pd.specializes.iter().map(|s| s.as_str()).collect();
            format!(" :> {}", bases.join(", "))
        };
        if pd.ports.is_empty() {
            out.push_str(&format!("    part def {}{};\n", pd.name, spec));
        } else {
            out.push_str(&format!("    part def {}{} {{\n", pd.name, spec));
            for p in &pd.ports {
                let dir = match p.explicit_direction {
                    Some(syssur_model::PortDirection::In) => "in ",
                    Some(syssur_model::PortDirection::Out) => "out ",
                    Some(syssur_model::PortDirection::InOut) => "inout ",
                    None => "",
                };
                let ty = match (&p.port_def, p.is_conjugated) {
                    (Some(d), true) => format!(" : ~{}", d.as_str()),
                    (Some(d), false) => format!(" : {}", d.as_str()),
                    (None, _) => String::new(),
                };
                out.push_str(&format!("        {dir}port {}{ty};\n", p.name));
            }
            out.push_str("    }\n");
        }
    }

    for port_def in graph.port_defs.values().filter(|p| in_pkg(&p.id)) {
        out.push_str(&format!("    port def {};\n", port_def.name));
    }

    for req in graph.requirements.values().filter(|r| in_pkg(&r.id)) {
        let kw = if req.is_usage {
            "requirement"
        } else {
            "requirement def"
        };
        out.push_str(&format!("    {kw} {};\n", req.name));
    }

    out.push_str("}\n");
    out
}

/// Converts lint, verification, and traceability results into SARIF 2.1.0 JSON for CI/CD integration.
pub fn to_sarif(
    lint: Option<&LintReport>,
    verify: Option<&VerifyReport>,
    trace: Option<&TraceabilityReport>,
) -> serde_json::Value {
    let mut results = Vec::new();
    let mut extra_rules: BTreeSet<String> = BTreeSet::new();

    if let Some(l) = lint {
        for d in &l.diagnostics {
            let level = match d.severity.as_str() {
                "error" => "error",
                "warning" => "warning",
                _ => "note",
            };
            let rule_id = match &d.rule {
                Some(r) => {
                    let id = format!("SYSSUR-LINT/{r}");
                    extra_rules.insert(id.clone());
                    id
                }
                None => "SYSSUR-LINT".to_string(),
            };
            results.push(json!({
                "ruleId": rule_id,
                "level": level,
                "message": { "text": d.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": d.file },
                        "region": { "startLine": d.line.max(1), "startColumn": d.column.max(1) }
                    }
                }]
            }));
        }
    }

    if let Some(v) = verify {
        for item in &v.verdicts {
            if item.status == "satisfied" {
                continue;
            }
            let level = if item.status == "violated" {
                "error"
            } else {
                "warning"
            };
            let msg = match &item.reason {
                Some(r) => format!("{} '{}': {}", item.status, item.name, r),
                None => format!("Constraint/Requirement '{}' is {}", item.name, item.status),
            };
            results.push(json!({
                "ruleId": "SYSSUR-VERIFY",
                "level": level,
                "message": { "text": msg },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": item.file },
                        "region": { "startLine": item.line.max(1), "startColumn": item.column.max(1) }
                    }
                }]
            }));
        }
    }

    if let Some(t) = trace {
        if !t.passed {
            results.push(json!({
                "ruleId": "SYSSUR-TRACE",
                "level": "error",
                "message": {
                    "text": format!(
                        "Traceability coverage below threshold: satisfy={:.1}%, verify={:.1}%, uncovered={:?}",
                        t.satisfy_coverage_pct, t.verify_coverage_pct, t.uncovered_requirements
                    )
                }
            }));
        }
    }

    let mut rules = vec![
        json!({ "id": "SYSSUR-LINT", "shortDescription": { "text": "SysML v2 syntax and semantic diagnostic" } }),
        json!({ "id": "SYSSUR-VERIFY", "shortDescription": { "text": "SysML v2 requirement or constraint verdict failure" } }),
        json!({ "id": "SYSSUR-TRACE", "shortDescription": { "text": "SysML v2 cross-package traceability coverage check" } }),
    ];
    for rid in extra_rules {
        let short = rid.strip_prefix("SYSSUR-LINT/").unwrap_or(&rid);
        rules.push(json!({
            "id": rid,
            "shortDescription": { "text": format!("SysML v2 lint rule: {short}") }
        }));
    }

    json!({
        "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/main/sarif-2.1/schema/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "syssur",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": rules
                }
            },
            "results": results
        }]
    })
}

pub fn count_file_errors(
    diagnostics: &[DiagnosticItem],
    modified_files: &BTreeSet<String>,
) -> usize {
    diagnostics
        .iter()
        .filter(|d| {
            matches!(d.severity, DiagnosticSeverity::Error)
                && (modified_files.is_empty() || modified_files.contains(&d.span.file))
        })
        .count()
}

/// Builds a policy-filtered `DefinitionGraph` for diagram exports (black-boxing restricted packages
/// to their public interfaces and omitting denied packages).
pub fn policy_filtered_graph<'a>(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    graph: &'a DefinitionGraph,
    policy: &dyn AccessPolicy,
) -> std::borrow::Cow<'a, DefinitionGraph> {
    let mut all_white_box = true;
    let mut filtered_files = BTreeMap::new();
    for (file, content) in files {
        match file_read_visibility(policy, graph, file) {
            Ok(PackageVisibility::WhiteBox) => {
                filtered_files.insert(file.clone(), content.clone());
            }
            Ok(PackageVisibility::BlackBox) => {
                all_white_box = false;
                let mut combined = String::new();
                for pkg_id in packages_in_file(graph, file) {
                    let vis = policy.package_visibility(&pkg_id);
                    if vis == PackageVisibility::WhiteBox || vis == PackageVisibility::BlackBox {
                        combined.push_str(&black_box_package_summary(graph, &pkg_id));
                        combined.push('\n');
                    }
                }
                filtered_files.insert(file.clone(), combined);
            }
            Ok(PackageVisibility::Deny) | Err(_) => {
                all_white_box = false;
            }
        }
    }
    if all_white_box {
        std::borrow::Cow::Borrowed(graph)
    } else {
        std::borrow::Cow::Owned(
            syssur_lang::SysmlEngine::parse_workspace_with_libraries(
                &filtered_files,
                external_libraries,
            )
            .graph,
        )
    }
}
