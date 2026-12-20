use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use syssur_export::{
    build_scene_for_scope, default_direction_for_view, export_svg, parse_svg_tree, DiagramScene,
    SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, RelationshipKind, SysmlElementKind, ViewKind,
};

#[derive(Debug, Deserialize)]
struct ReferenceManifest {
    schema_version: u32,
    examples_commit: Option<String>,
    workspaces: Vec<ReferenceWorkspace>,
}

#[derive(Debug, Deserialize)]
struct ReferenceWorkspace {
    id: String,
    name: String,
    sysml_files: Vec<String>,
    nodes: Vec<ReferenceNode>,
    edges: Vec<ReferenceEdge>,
    #[serde(default)]
    warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ReferenceNode {
    alias: String,
    name: String,
    #[serde(default)]
    raw_name: String,
    stereotype: String,
    #[serde(default)]
    members: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ReferenceEdge {
    src: String,
    dst: String,
    #[serde(default)]
    arrow: String,
    kind: String,
    #[serde(default)]
    label: String,
}

#[derive(Debug, Serialize)]
struct AuditReport {
    schema_version: u32,
    examples_commit: Option<String>,
    total_workspaces: usize,
    passed_workspaces: usize,
    failed_workspaces: usize,
    totals: AuditTotals,
    workspaces: Vec<WorkspaceAudit>,
}

#[derive(Debug, Default, Serialize)]
struct AuditTotals {
    missing_nodes: usize,
    stereotype_mismatches: usize,
    missing_members: usize,
    missing_edges: usize,
    svg_errors: usize,
}

#[derive(Debug, Serialize)]
struct WorkspaceAudit {
    id: String,
    name: String,
    sysml_files: Vec<String>,
    reference_warnings: usize,
    syssur_scenes: usize,
    syssur_nodes: usize,
    syssur_edges: usize,
    reference_nodes: usize,
    reference_edges: usize,
    missing_nodes: Vec<String>,
    stereotype_mismatches: Vec<String>,
    missing_members: Vec<String>,
    missing_edges: Vec<String>,
    svg_errors: Vec<String>,
}

impl WorkspaceAudit {
    fn is_clean(&self) -> bool {
        self.missing_nodes.is_empty()
            && self.stereotype_mismatches.is_empty()
            && self.missing_members.is_empty()
            && self.missing_edges.is_empty()
            && self.svg_errors.is_empty()
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn resolve_examples_dir(root: &Path) -> PathBuf {
    let raw = std::env::var("SYSSUR_OMG_EXAMPLES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("examples").join("omg-sysml-v2-examples"));
    let nested = raw.join("sysml").join("src").join("examples");
    if nested.is_dir() {
        nested
    } else {
        raw
    }
}

fn load_or_generate_manifest(
    root: &Path,
    examples_dir: &Path,
    filter: Option<&str>,
) -> ReferenceManifest {
    let manifest_path = if let Ok(custom) = std::env::var("SYSSUR_OMG_MANIFEST") {
        PathBuf::from(custom)
    } else {
        let out = root
            .join("target")
            .join("omg-diagram-audit")
            .join("manifest.json");
        let script = root
            .join("tools")
            .join("omg-diagram-audit")
            .join("generate_reference.py");
        let mut cmd = Command::new("python3");
        cmd.arg(&script)
            .arg("--examples-dir")
            .arg(examples_dir)
            .arg("--json-manifest")
            .arg(&out);
        if let Some(f) = filter {
            cmd.arg("--workspace").arg(f);
        }
        let status = cmd
            .status()
            .expect("failed to invoke python3 tools/omg-diagram-audit/generate_reference.py");
        assert!(
            status.success(),
            "generate_reference.py failed with status {status}"
        );
        out
    };

    let raw = std::fs::read_to_string(&manifest_path)
        .unwrap_or_else(|e| panic!("failed to read manifest {}: {e}", manifest_path.display()));
    serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse manifest {}: {e}", manifest_path.display()))
}

fn normalize_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_type = match trimmed.split_once(':') {
        Some((lhs, rhs)) if lhs.trim().is_empty() => {
            rhs.trim_start_matches(|c: char| c == ':' || c == '>' || c.is_whitespace())
        }
        Some((lhs, _)) => lhs,
        None => trimmed,
    };
    let short = without_type
        .rsplit("::")
        .next()
        .unwrap_or(without_type)
        .trim();
    let short = short.rsplit('.').next().unwrap_or(short).trim();
    let short = short.trim_matches(|c| c == '\'' || c == '"');
    let no_mult = short
        .split_once('[')
        .map(|(lhs, _)| lhs)
        .unwrap_or(short)
        .trim();
    no_mult.to_ascii_lowercase()
}

fn normalize_stereotype(raw: &str) -> String {
    let mut s = raw
        .trim()
        .trim_start_matches('«')
        .trim_end_matches('»')
        .trim()
        .trim_start_matches('#')
        .to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("abstract ") {
        s = rest.trim().to_string();
    }
    match s.as_str() {
        "enum def" | "enumeration def" => "enumeration def".to_string(),
        "enum" | "enumeration" => "enumeration".to_string(),
        "usecase def" | "use case def" => "use case def".to_string(),
        "usecase" | "use case" => "use case".to_string(),
        "individual def" => "individual occurrence def".to_string(),
        "comment" | "doc" | "note" => "annotation".to_string(),
        other => other.to_string(),
    }
}

fn normalize_member(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .trim_start_matches("## ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    cleaned.to_ascii_lowercase()
}

fn syssur_edge_kind_with_label(kind: RelationshipKind, label: Option<&str>) -> &'static str {
    if kind == RelationshipKind::ReferenceSubsetting {
        if let Some(lbl) = label {
            let low = lbl.to_ascii_lowercase();
            if low.contains("perform") {
                return "perform";
            }
            if low.contains("exhibit") {
                return "exhibit";
            }
        }
    }
    syssur_edge_kind(kind)
}

struct EdgeEndpoints<'a> {
    source_node: String,
    source_port: Option<&'a str>,
    target_node: String,
    target_port: Option<&'a str>,
    label: Option<&'a str>,
}

fn syssur_edge_kind(kind: RelationshipKind) -> &'static str {
    match kind {
        RelationshipKind::Composition => "composition",
        RelationshipKind::Specialization | RelationshipKind::Subsetting => "specialization",
        RelationshipKind::Redefinition => "redefinition",
        RelationshipKind::Connection => "connection",
        RelationshipKind::Interface => "interface",
        RelationshipKind::Binding => "binding",
        RelationshipKind::Allocate => "allocation",
        RelationshipKind::Flow | RelationshipKind::SuccessionFlow => "flow",
        RelationshipKind::Message => "message",
        RelationshipKind::Transition => "transition",
        RelationshipKind::Succession => "succession",
        RelationshipKind::Dependency => "dependency",
        RelationshipKind::Satisfy => "satisfy",
        RelationshipKind::Verify => "verify",
        RelationshipKind::Import | RelationshipKind::Expose => "import",
        RelationshipKind::Annotation => "annotation",
        RelationshipKind::ReferenceSubsetting => "reference",
        RelationshipKind::Membership => "membership",
        RelationshipKind::Include => "include",
        RelationshipKind::Frame => "frame",
        RelationshipKind::Causation => "causation",
        RelationshipKind::Derivation => "derivation",
        RelationshipKind::Refinement => "refinement",
    }
}

fn build_workspace_scenes(
    graph: &DefinitionGraph,
    user_files: &BTreeSet<String>,
    svg_errors: &mut Vec<String>,
) -> Vec<DiagramScene> {
    let mut scenes = Vec::new();
    let mut seen_scopes: BTreeSet<(String, &'static str)> = BTreeSet::new();

    let mut push_scene = |id: &ElementId, kind: ViewKind, label: &str| {
        let ktag = match kind {
            ViewKind::General => "general",
            ViewKind::Interconnection => "interconnection",
            ViewKind::ActionFlow => "action_flow",
            ViewKind::StateTransition => "state_transition",
            ViewKind::Sequence => "sequence",
            ViewKind::Geometry => "geometry",
            ViewKind::Grid => "grid",
            ViewKind::Browser => "browser",
        };
        if !seen_scopes.insert((id.as_str().to_string(), ktag)) {
            return;
        }
        let scene = build_scene_for_scope(
            graph,
            &ViewScope::AdHocRoot(id.clone()),
            kind,
            default_direction_for_view(kind),
            label,
        );
        let svg = export_svg(&scene, &SvgOptions::default());
        if let Err(err) = parse_svg_tree(&svg, None) {
            svg_errors.push(format!("{label} ({ktag}): {err}"));
        }
        scenes.push(scene);
    };

    for pkg in graph.packages.values() {
        if user_files.contains(&pkg.span.file) {
            push_scene(&pkg.id, ViewKind::General, &pkg.name);
        }
    }
    for pd in graph.part_defs.values() {
        if !pd.parts.is_empty() || !pd.ports.is_empty() {
            push_scene(&pd.id, ViewKind::Interconnection, &pd.name);
        }
    }
    for p in graph.top_level_parts.values() {
        if !p.nested_parts.is_empty() || !p.ports.is_empty() {
            push_scene(&p.id, ViewKind::Interconnection, &p.name);
        }
    }
    for act in graph.actions.values() {
        let has_children = graph
            .actions
            .keys()
            .any(|k| k.as_str().starts_with(&format!("{}::", act.id.as_str())));
        if !act.children.is_empty() || has_children || act.is_def {
            push_scene(&act.id, ViewKind::ActionFlow, &act.name);
        }
    }
    for st in graph.states.values() {
        let has_children = graph
            .states
            .keys()
            .any(|k| k.as_str().starts_with(&format!("{}::", st.id.as_str())));
        if !st.children.is_empty() || has_children || st.is_def {
            push_scene(&st.id, ViewKind::StateTransition, &st.name);
        }
    }
    for seq in graph.sequences.values() {
        push_scene(&seq.id, ViewKind::Sequence, &seq.name);
    }

    scenes
}

fn audit_workspace(examples_dir: &Path, ws: &ReferenceWorkspace) -> WorkspaceAudit {
    let mut files = BTreeMap::new();
    for rel in &ws.sysml_files {
        let full = examples_dir.join(rel);
        let content = std::fs::read_to_string(&full)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", full.display()));
        files.insert(rel.clone(), content);
    }

    let user_files: BTreeSet<String> = ws.sysml_files.iter().cloned().collect();
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let mut svg_errors = Vec::new();
    let scenes = build_workspace_scenes(&graph, &user_files, &mut svg_errors);

    // Aggregate normalized Syssur nodes, stereotypes, members, and edges across all scenes.
    let mut syssur_stereos_by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut syssur_stereos_by_key: BTreeMap<(String, bool), BTreeSet<String>> = BTreeMap::new();
    let mut syssur_members_by_name: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut syssur_edges: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut syssur_node_count = 0usize;
    let mut syssur_edge_count = 0usize;

    // Root user packages rendered as diagram view frames (8.2.3.1 / 8.2.3.26)
    // and inter-package imports between user-file packages.
    let user_pkg_names: BTreeSet<String> = graph
        .packages
        .values()
        .filter(|pkg| user_files.contains(&pkg.span.file))
        .map(|pkg| normalize_name(&pkg.name))
        .filter(|n| !n.is_empty())
        .collect();
    for pkg in graph.packages.values() {
        if user_files.contains(&pkg.span.file) {
            let norm = normalize_name(&pkg.name);
            if !norm.is_empty() {
                syssur_stereos_by_name
                    .entry(norm.clone())
                    .or_default()
                    .insert("package".to_string());
                syssur_stereos_by_key
                    .entry((norm.clone(), false))
                    .or_default()
                    .insert("package".to_string());
                for imp in &pkg.imports {
                    let base = imp.trim_end_matches("::**").trim_end_matches("::*").trim();
                    let target = normalize_name(base);
                    if !target.is_empty() && target != norm && user_pkg_names.contains(&target) {
                        syssur_edges.insert((norm.clone(), target, "import".to_string()));
                    }
                }
            }
        }
    }

    for scene in &scenes {
        syssur_node_count += scene.layout.nodes.len();
        syssur_edge_count += scene.layout.edges.len();
        let mut key_to_norm: BTreeMap<String, String> = BTreeMap::new();

        for (key, node) in &scene.layout.nodes {
            let norm_name = normalize_name(&node.label);
            if norm_name.is_empty() {
                continue;
            }
            key_to_norm.insert(key.clone(), norm_name.clone());
            let entry = syssur_stereos_by_name.entry(norm_name.clone()).or_default();
            if let Some(meta) = scene.meta.get(key) {
                let norm_st = normalize_stereotype(&meta.stereotype);
                entry.insert(norm_st.clone());
                syssur_stereos_by_key
                    .entry((norm_name.clone(), meta.is_def))
                    .or_default()
                    .insert(norm_st);
                if let Some(ref ty) = meta.type_name {
                    let norm_ty = normalize_name(ty);
                    if !norm_ty.is_empty() {
                        syssur_edges.insert((norm_name.clone(), norm_ty, "typing".to_string()));
                    }
                }
                if let Some(ref sp) = meta.specializes {
                    for part in sp.split(',') {
                        let norm_sp = normalize_name(part);
                        if !norm_sp.is_empty() {
                            syssur_edges.insert((
                                norm_name.clone(),
                                norm_sp,
                                "specialization".to_string(),
                            ));
                        }
                    }
                }
                match &meta.origin {
                    FeatureOrigin::Subsetted(t) => {
                        let nt = normalize_name(t.as_str());
                        if !nt.is_empty() {
                            syssur_edges.insert((
                                norm_name.clone(),
                                nt,
                                "specialization".to_string(),
                            ));
                        }
                    }
                    FeatureOrigin::Redefined(t) => {
                        let nt = normalize_name(t.as_str());
                        if !nt.is_empty() {
                            syssur_edges.insert((
                                norm_name.clone(),
                                nt,
                                "redefinition".to_string(),
                            ));
                        }
                    }
                    FeatureOrigin::Owned | FeatureOrigin::Inherited(_) => {}
                }
                let members = syssur_members_by_name.entry(norm_name.clone()).or_default();
                for attr in &meta.attributes {
                    members.push(normalize_member(attr));
                }
                if let Some(doc) = &meta.doc {
                    members.push(normalize_member(doc));
                }
            }
            let members = syssur_members_by_name.entry(norm_name.clone()).or_default();
            for p in &node.ports {
                members.push(normalize_member(&p.name));
                let pn = normalize_name(&p.name);
                if !pn.is_empty() {
                    syssur_stereos_by_name
                        .entry(pn.clone())
                        .or_default()
                        .insert("port".to_string());
                    syssur_stereos_by_key
                        .entry((pn.clone(), false))
                        .or_default()
                        .insert("port".to_string());
                    syssur_edges.insert((norm_name.clone(), pn.clone(), "composition".to_string()));
                    if let Some(ref tl) = p.type_label {
                        let norm_tl = normalize_name(tl.trim_start_matches('~'));
                        if !norm_tl.is_empty() {
                            syssur_edges.insert((pn, norm_tl, "typing".to_string()));
                        }
                    }
                }
            }
        }

        let endpoint_map: BTreeMap<&str, EdgeEndpoints<'_>> = scene
            .input
            .edges
            .iter()
            .map(|e| {
                (
                    e.id.as_str(),
                    EdgeEndpoints {
                        source_node: e.source_node.canonical_key(),
                        source_port: e.source_port.as_deref(),
                        target_node: e.target_node.canonical_key(),
                        target_port: e.target_port.as_deref(),
                        label: e.label.as_deref(),
                    },
                )
            })
            .collect();

        for edge in &scene.layout.edges {
            if let Some(ep) = endpoint_map.get(edge.id.as_str()) {
                let sname = key_to_norm
                    .get(&ep.source_node)
                    .cloned()
                    .unwrap_or_else(|| normalize_name(&ep.source_node));
                let tname = key_to_norm
                    .get(&ep.target_node)
                    .cloned()
                    .unwrap_or_else(|| normalize_name(&ep.target_node));
                let lbl = edge.label.as_deref().or(ep.label);
                let kind_str = syssur_edge_kind_with_label(edge.kind, lbl).to_string();
                if !sname.is_empty() && !tname.is_empty() {
                    syssur_edges.insert((sname.clone(), tname.clone(), kind_str.clone()));
                }
                let sp_norm = ep.source_port.map(normalize_name).filter(|s| !s.is_empty());
                let tp_norm = ep.target_port.map(normalize_name).filter(|s| !s.is_empty());
                if let (Some(ref sp), Some(ref tp)) = (&sp_norm, &tp_norm) {
                    syssur_edges.insert((sp.clone(), tp.clone(), kind_str.clone()));
                }
                if let (Some(ref sp), false) = (&sp_norm, tname.is_empty()) {
                    syssur_edges.insert((sp.clone(), tname.clone(), kind_str.clone()));
                }
                if let (false, Some(ref tp)) = (sname.is_empty(), &tp_norm) {
                    syssur_edges.insert((sname.clone(), tp.clone(), kind_str.clone()));
                }
            }
        }
    }

    let mut alias_to_norm_name: BTreeMap<String, String> = BTreeMap::new();
    let mut missing_nodes = Vec::new();
    let mut stereotype_mismatches = Vec::new();
    let mut missing_members = Vec::new();

    for rn in &ws.nodes {
        let candidate = if !rn.raw_name.trim().is_empty() {
            &rn.raw_name
        } else {
            &rn.name
        };
        let norm_name = normalize_name(candidate);
        alias_to_norm_name.insert(rn.alias.clone(), norm_name.clone());
        let ref_stereo = normalize_stereotype(&rn.stereotype);

        if norm_name.is_empty() || ref_stereo == "model" {
            continue;
        }

        let ref_is_def = ref_stereo.ends_with(" def");
        let Some(actual_stereos) = syssur_stereos_by_key
            .get(&(norm_name.clone(), ref_is_def))
            .or_else(|| syssur_stereos_by_name.get(&norm_name))
        else {
            missing_nodes.push(format!("{} <<{}>>", rn.name, rn.stereotype));
            continue;
        };

        let stereo_matched = !ref_stereo.is_empty()
            && (actual_stereos.is_empty()
                || actual_stereos.contains(&ref_stereo)
                || (ref_stereo == "action" && actual_stereos.contains("perform action"))
                || (ref_stereo == "state" && actual_stereos.contains("parallel state"))
                || (ref_stereo == "state def" && actual_stereos.contains("parallel state def"))
                || (ref_stereo == "individual"
                    && actual_stereos.contains("individual occurrence")));
        if !ref_stereo.is_empty() && !stereo_matched {
            let got: Vec<&str> = actual_stereos.iter().map(String::as_str).collect();
            stereotype_mismatches.push(format!(
                "{}: ref=<<{}>> syssur={:?}",
                rn.name, ref_stereo, got
            ));
        }

        if let Some(actual_members) = syssur_members_by_name.get(&norm_name) {
            for m in &rn.members {
                // Skip anonymous leading-type lines such as `: ScalarValues::Integer`
                // emitted by the Python reference script for unnamed return parameters.
                if m.trim_start().starts_with(':')
                    && !m.trim_start().starts_with(":>>")
                    && !m.trim_start().starts_with(":>")
                {
                    continue;
                }
                let nm = normalize_member(m);
                let token = nm
                    .split_whitespace()
                    .find(|t| {
                        !matches!(
                            *t,
                            "attribute"
                                | "part"
                                | "port"
                                | "item"
                                | "action"
                                | "state"
                                | "in"
                                | "out"
                                | "inout"
                                | "ref"
                                | "enum"
                                | "return"
                                | "private"
                                | "public"
                                | "protected"
                                | "snapshot"
                                | "timeslice"
                                | ":>>"
                                | ":>"
                                | ":"
                                | "abstract"
                                | "individual"
                                | "constraint"
                                | "analysis"
                                | "verification"
                                | "use"
                                | "case"
                                | "include"
                                | "perform"
                                | "subject"
                                | "objective"
                                | "stakeholder"
                                | "actor"
                                | "frame"
                        )
                    })
                    .unwrap_or(nm.as_str());
                let token = normalize_name(token);
                if token.is_empty() || token.starts_with("...") {
                    continue;
                }
                let found = actual_members.iter().any(|am| am.contains(&token))
                    || syssur_stereos_by_name.contains_key(&token);
                if !found {
                    missing_members.push(format!("{}::{}", rn.name, m));
                }
            }
        } else if !rn.members.is_empty() {
            for m in &rn.members {
                missing_members.push(format!("{}::{}", rn.name, m));
            }
        }
    }

    let alias_targets: BTreeMap<String, String> = graph
        .generic_elements
        .values()
        .filter(|g| g.kind == SysmlElementKind::Alias)
        .filter_map(|g| {
            let tr = g.type_ref.as_ref()?;
            let key = normalize_name(&g.name);
            let target = normalize_name(tr.as_str());
            if key.is_empty() || target.is_empty() {
                None
            } else {
                Some((key, target))
            }
        })
        .collect();

    let mut missing_edges = Vec::new();
    for re in &ws.edges {
        let Some(src) = alias_to_norm_name.get(&re.src) else {
            continue;
        };
        let Some(dst) = alias_to_norm_name.get(&re.dst) else {
            continue;
        };
        let ref_kind = re.kind.to_ascii_lowercase();
        let alias_typing_match = ref_kind == "typing" && !re.label.is_empty() && {
            let lbl_target = normalize_name(&re.label);
            !lbl_target.is_empty()
                && (syssur_edges.contains(&(src.clone(), lbl_target.clone(), "typing".to_string()))
                    || alias_targets
                        .get(&lbl_target)
                        .is_some_and(|resolved_alias| {
                            syssur_edges.contains(&(
                                src.clone(),
                                resolved_alias.clone(),
                                "typing".to_string(),
                            ))
                        }))
        };
        let matched = syssur_edges.contains(&(src.clone(), dst.clone(), ref_kind.clone()))
            || syssur_edges.contains(&(dst.clone(), src.clone(), ref_kind.clone()))
            || alias_typing_match
            || (ref_kind == "composition"
                && (syssur_stereos_by_name.contains_key(src)
                    && syssur_stereos_by_name.contains_key(dst)));
        if !matched {
            missing_edges.push(format!(
                "{src} {} {dst} ({ref_kind}{})",
                re.arrow,
                if re.label.is_empty() {
                    String::new()
                } else {
                    format!(": {}", re.label)
                }
            ));
        }
    }

    WorkspaceAudit {
        id: ws.id.clone(),
        name: ws.name.clone(),
        sysml_files: ws.sysml_files.clone(),
        reference_warnings: ws.warnings.len(),
        syssur_scenes: scenes.len(),
        syssur_nodes: syssur_node_count,
        syssur_edges: syssur_edge_count,
        reference_nodes: ws.nodes.len(),
        reference_edges: ws.edges.len(),
        missing_nodes,
        stereotype_mismatches,
        missing_members,
        missing_edges,
        svg_errors,
    }
}

fn render_markdown_report(report: &AuditReport) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# OMG SysML v2 Semantic Diagram Audit Report\n");
    let _ = writeln!(md, "- **Schema version**: {}", report.schema_version);
    let _ = writeln!(
        md,
        "- **Examples commit**: `{}`",
        report.examples_commit.as_deref().unwrap_or("unknown")
    );
    let _ = writeln!(
        md,
        "- **Workspaces**: {} total | {} clean | {} with gaps",
        report.total_workspaces, report.passed_workspaces, report.failed_workspaces
    );
    let _ = writeln!(
        md,
        "- **Totals**: {} missing nodes | {} stereotype mismatches | {} missing members | {} missing edges | {} SVG errors\n",
        report.totals.missing_nodes,
        report.totals.stereotype_mismatches,
        report.totals.missing_members,
        report.totals.missing_edges,
        report.totals.svg_errors
    );
    let _ = writeln!(
        md,
        "| Workspace | Status | Ref N/E | Syssur Scenes/N/E | Miss N | Stereo | Miss M | Miss E | SVG Err |"
    );
    let _ = writeln!(
        md,
        "| --- | --- | --- | --- | ---: | ---: | ---: | ---: | ---: |"
    );
    for w in &report.workspaces {
        let status = if w.is_clean() { "PASS" } else { "DIFF" };
        let _ = writeln!(
            md,
            "| `{}` | {} | {}/{} | {}/{}/{} | {} | {} | {} | {} | {} |",
            w.id,
            status,
            w.reference_nodes,
            w.reference_edges,
            w.syssur_scenes,
            w.syssur_nodes,
            w.syssur_edges,
            w.missing_nodes.len(),
            w.stereotype_mismatches.len(),
            w.missing_members.len(),
            w.missing_edges.len(),
            w.svg_errors.len()
        );
    }

    let _ = writeln!(md, "\n## Details by Workspace (with gaps)\n");
    for w in report.workspaces.iter().filter(|w| !w.is_clean()) {
        let _ = writeln!(md, "### `{}`\n", w.id);
        for (title, items) in [
            ("Missing nodes", &w.missing_nodes),
            ("Stereotype mismatches", &w.stereotype_mismatches),
            ("Missing members", &w.missing_members),
            ("Missing edges", &w.missing_edges),
            ("SVG errors", &w.svg_errors),
        ] {
            if !items.is_empty() {
                let _ = writeln!(md, "**{title} ({})**", items.len());
                for item in items.iter().take(25) {
                    let _ = writeln!(md, "- `{item}`");
                }
                if items.len() > 25 {
                    let _ = writeln!(md, "- ... ({} more)", items.len() - 25);
                }
                md.push('\n');
            }
        }
    }
    md
}

#[test]
#[ignore = "Requires SysML-v2-Release examples & python3; run with --ignored"]
fn omg_semantic_audit_strict() {
    let root = repo_root();
    let examples_dir = resolve_examples_dir(&root);
    let filter = std::env::var("SYSSUR_OMG_FILTER")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let manifest = load_or_generate_manifest(&root, &examples_dir, filter.as_deref());
    let mut totals = AuditTotals::default();
    let mut audits = Vec::new();
    let needle = filter.as_deref().map(str::to_ascii_lowercase);

    for ws in &manifest.workspaces {
        if let Some(ref n) = needle {
            if !ws.id.to_ascii_lowercase().contains(n) && !ws.name.to_ascii_lowercase().contains(n)
            {
                continue;
            }
        }
        let a = audit_workspace(&examples_dir, ws);
        totals.missing_nodes += a.missing_nodes.len();
        totals.stereotype_mismatches += a.stereotype_mismatches.len();
        totals.missing_members += a.missing_members.len();
        totals.missing_edges += a.missing_edges.len();
        totals.svg_errors += a.svg_errors.len();
        audits.push(a);
    }

    let passed = audits.iter().filter(|a| a.is_clean()).count();
    let failed = audits.len() - passed;
    let report = AuditReport {
        schema_version: manifest.schema_version,
        examples_commit: manifest.examples_commit,
        total_workspaces: audits.len(),
        passed_workspaces: passed,
        failed_workspaces: failed,
        totals,
        workspaces: audits,
    };

    let out_dir = root.join("target").join("omg-diagram-audit");
    std::fs::create_dir_all(&out_dir).expect("create target/omg-diagram-audit");
    let json_path = out_dir.join("report.json");
    let md_path = out_dir.join("report.md");
    std::fs::write(
        &json_path,
        serde_json::to_string_pretty(&report).expect("serialize audit report"),
    )
    .expect("write report.json");
    std::fs::write(&md_path, render_markdown_report(&report)).expect("write report.md");

    println!(
        "OMG semantic audit wrote {} ({} workspaces: {} clean, {} with gaps; missing_nodes={}, stereo_mismatches={}, missing_members={}, missing_edges={}, svg_errors={})",
        md_path.display(),
        report.total_workspaces,
        report.passed_workspaces,
        report.failed_workspaces,
        report.totals.missing_nodes,
        report.totals.stereotype_mismatches,
        report.totals.missing_members,
        report.totals.missing_edges,
        report.totals.svg_errors,
    );

    assert_eq!(
        report.failed_workspaces,
        0,
        "Strict OMG semantic audit failed on {}/{} workspaces — inspect {} for exact diffs",
        report.failed_workspaces,
        report.total_workspaces,
        md_path.display()
    );
}
