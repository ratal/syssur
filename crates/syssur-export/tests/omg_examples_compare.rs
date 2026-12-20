use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syssur_export::{
    build_scene_for_scope, default_direction_for_view, export_svg, parse_svg_tree, DiagramScene,
    ExportTheme, SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_model::{DefinitionGraph, DiagnosticSeverity, ElementId, ViewKind};

#[derive(Debug, Default, Deserialize)]
struct UpstreamKnownGaps {
    #[serde(default)]
    parse_error_files: Vec<String>,
}

#[derive(Debug, Clone)]
struct CompareWorkspaceSpec {
    id: String,
    slug: String,
    category: String,
    ref_svg_rel: String,
    ref_puml_rel: String,
    sysml_rel_files: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ManifestNode {
    key: String,
    label: String,
    shape: String,
    stereotype: String,
    is_def: bool,
    members: Vec<String>,
    ports: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ManifestEdge {
    source: String,
    target: String,
    kind: String,
    label: String,
}

#[derive(Debug, Serialize)]
struct ManifestScene {
    title: String,
    view_kind: String,
    scope_id: String,
    svg_rel_path: String,
    node_count: usize,
    edge_count: usize,
    nodes: Vec<ManifestNode>,
    edges: Vec<ManifestEdge>,
}

#[derive(Debug, Serialize)]
struct ManifestWorkspace {
    id: String,
    slug: String,
    category: String,
    reference_svg: String,
    reference_puml: String,
    sysml_files: Vec<String>,
    semantic_element_count: usize,
    parse_errors: Vec<String>,
    upstream_parse_errors: Vec<String>,
    svg_errors: Vec<String>,
    scenes: Vec<ManifestScene>,
}

#[derive(Debug, Serialize)]
struct CompareManifest {
    release_dir: String,
    total_workspaces: usize,
    total_scenes: usize,
    total_svg_errors: usize,
    workspaces: Vec<ManifestWorkspace>,
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn release_dir() -> PathBuf {
    if let Ok(v) = std::env::var("SYSSUR_OMG_RELEASE_DIR") {
        let p = PathBuf::from(v);
        if p.is_absolute() {
            return p;
        }
        return repo_root().join(p);
    }
    repo_root().join("SysML-v2-Release")
}

fn output_dir() -> PathBuf {
    if let Ok(v) = std::env::var("SYSSUR_OMG_COMPARE_OUT") {
        let p = PathBuf::from(v);
        if p.is_absolute() {
            return p;
        }
        return repo_root().join(p);
    }
    repo_root().join("target/omg-compare")
}

fn load_upstream_gaps() -> UpstreamKnownGaps {
    let p = repo_root().join("tools/omg-conformance/upstream_known_gaps.json");
    std::fs::read_to_string(&p)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn slugify(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_underscore = false;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = out.trim_end_matches('_');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.to_string()
    }
}

fn collect_files_with_ext(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for path in children {
        if path.is_dir() {
            collect_files_with_ext(&path, ext, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
            out.push(path);
        }
    }
}

fn to_slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn view_kind_tag(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::General => "general",
        ViewKind::Interconnection => "interconnection",
        ViewKind::ActionFlow => "action_flow",
        ViewKind::StateTransition => "state_transition",
        ViewKind::Sequence => "sequence",
        ViewKind::Geometry => "geometry",
        ViewKind::Grid => "grid",
        ViewKind::Browser => "browser",
    }
}

fn discover_workspaces(
    src_root: &Path,
    examples_root: &Path,
    diagrams_root: &Path,
    filter: Option<&str>,
) -> Vec<CompareWorkspaceSpec> {
    let mut ref_svgs = Vec::new();
    collect_files_with_ext(diagrams_root, "svg", &mut ref_svgs);

    let mut specs = Vec::new();
    for ref_svg in ref_svgs {
        let Ok(rel_svg) = ref_svg.strip_prefix(diagrams_root) else {
            continue;
        };
        let first_comp = rel_svg
            .components()
            .next()
            .and_then(|c| c.as_os_str().to_str())
            .unwrap_or("");
        let is_simple = first_comp == "Simple Tests";
        let category = if is_simple {
            "Simple Tests"
        } else {
            "Example Workspaces"
        };
        let id = to_slash(&rel_svg.with_extension(""));
        if let Some(flt) = filter {
            if !id.to_ascii_lowercase().contains(flt) {
                continue;
            }
        }
        let ref_puml = ref_svg.with_extension("puml");
        assert!(
            ref_puml.is_file(),
            "missing companion .puml for {}",
            ref_svg.display()
        );

        let sysml_paths: Vec<PathBuf> = if is_simple {
            let stem = ref_svg
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            let candidate = examples_root
                .join("Simple Tests")
                .join(format!("{stem}.sysml"));
            assert!(
                candidate.is_file(),
                "missing source .sysml {} for {}",
                candidate.display(),
                ref_svg.display()
            );
            vec![candidate]
        } else {
            let rel_parent = rel_svg.parent().unwrap_or_else(|| Path::new(""));
            let folder = examples_root.join(rel_parent);
            let mut direct = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&folder) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("sysml") {
                        direct.push(p);
                    }
                }
            }
            direct.sort();
            assert!(
                !direct.is_empty(),
                "no .sysml files found in {} for {}",
                folder.display(),
                ref_svg.display()
            );
            direct
        };

        let sysml_rel_files = sysml_paths
            .iter()
            .map(|p| to_slash(p.strip_prefix(src_root).unwrap_or(p)))
            .collect();
        let ref_svg_rel = to_slash(ref_svg.strip_prefix(src_root).unwrap_or(&ref_svg));
        let ref_puml_rel = to_slash(ref_puml.strip_prefix(src_root).unwrap_or(&ref_puml));

        specs.push(CompareWorkspaceSpec {
            slug: slugify(&id),
            id,
            category: category.to_string(),
            ref_svg_rel,
            ref_puml_rel,
            sysml_rel_files,
        });
    }
    specs
}

fn build_pkg_index(examples_root: &Path) -> BTreeMap<String, PathBuf> {
    let mut all_sysml = Vec::new();
    collect_files_with_ext(examples_root, "sysml", &mut all_sysml);
    let mut pkg_to_file = BTreeMap::new();
    for sp in all_sysml {
        if sp.components().any(|c| c.as_os_str() == "diagrams") {
            continue;
        }
        let Ok(txt) = std::fs::read_to_string(&sp) else {
            continue;
        };
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix("package ") {
                let pkg = rest
                    .split('{')
                    .next()
                    .unwrap_or(rest)
                    .trim()
                    .trim_matches('\'')
                    .to_string();
                if !pkg.is_empty() {
                    pkg_to_file.insert(pkg, sp.clone());
                }
                break;
            }
        }
    }
    pkg_to_file
}

fn load_workspace_with_imports(
    src_root: &Path,
    spec: &CompareWorkspaceSpec,
    pkg_to_file: &BTreeMap<String, PathBuf>,
) -> (BTreeMap<String, String>, BTreeSet<String>) {
    let mut files = BTreeMap::new();
    let mut user_files = BTreeSet::new();
    for rel in &spec.sysml_rel_files {
        let full = src_root.join(rel);
        let content = std::fs::read_to_string(&full)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", full.display()));
        files.insert(rel.clone(), content);
        user_files.insert(rel.clone());
    }

    let mut pending_imports: Vec<String> = files.values().cloned().collect();
    let mut seen_extra: BTreeSet<String> = files.keys().cloned().collect();
    while let Some(txt) = pending_imports.pop() {
        for line in txt.lines() {
            let t = line.trim();
            if t.starts_with("//") {
                continue;
            }
            let imp_rest = t
                .strip_prefix("private import ")
                .or_else(|| t.strip_prefix("public import "))
                .or_else(|| t.strip_prefix("import "));
            if let Some(rest) = imp_rest {
                let pkg = rest
                    .split("::")
                    .next()
                    .unwrap_or(rest)
                    .trim_end_matches(';')
                    .trim()
                    .trim_matches('\'')
                    .to_string();
                if let Some(fp) = pkg_to_file.get(&pkg) {
                    let rel = to_slash(fp.strip_prefix(src_root).unwrap_or(fp));
                    if seen_extra.insert(rel.clone()) {
                        if let Ok(extra_txt) = std::fs::read_to_string(fp) {
                            pending_imports.push(extra_txt.clone());
                            files.insert(rel, extra_txt);
                        }
                    }
                }
            }
        }
    }
    (files, user_files)
}

fn collect_ordered_scenes(
    graph: &DefinitionGraph,
    user_files: &BTreeSet<String>,
) -> Vec<(String, String, DiagramScene)> {
    let mut general = Vec::new();
    let mut other = Vec::new();
    let mut seen_scopes: BTreeSet<(String, &'static str)> = BTreeSet::new();

    let mut push = |scope: ViewScope,
                    scope_id: &ElementId,
                    kind: ViewKind,
                    label: &str,
                    into: &mut Vec<(String, String, DiagramScene)>| {
        let ktag = view_kind_tag(kind);
        if !seen_scopes.insert((scope_id.as_str().to_string(), ktag)) {
            return;
        }
        let scene =
            build_scene_for_scope(graph, &scope, kind, default_direction_for_view(kind), label);
        if scene.input.nodes.is_empty() {
            return;
        }
        into.push((scope_id.as_str().to_string(), ktag.to_string(), scene));
    };

    // Always emit the whole-workspace structural view first so every example has one.
    let ws_scene = build_scene_for_scope(
        graph,
        &ViewScope::Workspace,
        ViewKind::General,
        default_direction_for_view(ViewKind::General),
        "All packages",
    );
    if !ws_scene.input.nodes.is_empty() {
        general.push((
            "__workspace__".to_string(),
            "workspace".to_string(),
            ws_scene,
        ));
    }

    // Emit workspace-level behavioral overview tabs when user files contain them.
    let has_user_actions = graph
        .actions
        .values()
        .any(|a| user_files.contains(&a.span.file));
    if has_user_actions {
        let ws_act = build_scene_for_scope(
            graph,
            &ViewScope::Workspace,
            ViewKind::ActionFlow,
            default_direction_for_view(ViewKind::ActionFlow),
            "All actions",
        );
        if !ws_act.input.nodes.is_empty() {
            general.push((
                "__workspace_actions__".to_string(),
                "workspace_actions".to_string(),
                ws_act,
            ));
        }
    }
    let has_user_states = graph
        .states
        .values()
        .any(|s| user_files.contains(&s.span.file));
    if has_user_states {
        let ws_st = build_scene_for_scope(
            graph,
            &ViewScope::Workspace,
            ViewKind::StateTransition,
            default_direction_for_view(ViewKind::StateTransition),
            "All states",
        );
        if !ws_st.input.nodes.is_empty() {
            general.push((
                "__workspace_states__".to_string(),
                "workspace_states".to_string(),
                ws_st,
            ));
        }
    }
    let has_user_seqs = graph.sequences.values().any(|s| {
        user_files.contains(&s.span.file) && (!s.lifelines.is_empty() || !s.messages.is_empty())
    });
    if has_user_seqs {
        let ws_seq = build_scene_for_scope(
            graph,
            &ViewScope::Workspace,
            ViewKind::Sequence,
            default_direction_for_view(ViewKind::Sequence),
            "All sequences",
        );
        if !ws_seq.input.nodes.is_empty() {
            general.push((
                "__workspace_sequences__".to_string(),
                "workspace_sequences".to_string(),
                ws_seq,
            ));
        }
    }

    for pkg in graph.packages.values() {
        if user_files.contains(&pkg.span.file) {
            push(
                ViewScope::AdHocRoot(pkg.id.clone()),
                &pkg.id,
                ViewKind::General,
                &pkg.name,
                &mut general,
            );
        }
    }
    for pd in graph.part_defs.values() {
        if user_files.contains(&pd.span.file) && !pd.id.as_str().contains("::") {
            push(
                ViewScope::AdHocRoot(pd.id.clone()),
                &pd.id,
                ViewKind::General,
                &pd.name,
                &mut general,
            );
        }
        if user_files.contains(&pd.span.file) && (!pd.parts.is_empty() || !pd.ports.is_empty()) {
            push(
                ViewScope::AdHocRoot(pd.id.clone()),
                &pd.id,
                ViewKind::Interconnection,
                &pd.name,
                &mut other,
            );
        }
    }
    for p in graph.top_level_parts.values() {
        if user_files.contains(&p.span.file) && !p.id.as_str().contains("::") {
            push(
                ViewScope::AdHocRoot(p.id.clone()),
                &p.id,
                ViewKind::General,
                &p.name,
                &mut general,
            );
        }
        if user_files.contains(&p.span.file) && (!p.nested_parts.is_empty() || !p.ports.is_empty())
        {
            push(
                ViewScope::AdHocRoot(p.id.clone()),
                &p.id,
                ViewKind::Interconnection,
                &p.name,
                &mut other,
            );
        }
    }
    for view in graph.views.values() {
        if user_files.contains(&view.span.file) {
            push(
                ViewScope::SysmlView(view.id.clone()),
                &view.id,
                view.kind,
                &view.name,
                &mut other,
            );
        }
    }
    for act in graph.actions.values() {
        if !user_files.contains(&act.span.file) {
            continue;
        }
        let has_children = graph
            .actions
            .keys()
            .any(|k| k.as_str().starts_with(&format!("{}::", act.id.as_str())));
        if !act.children.is_empty() || has_children || act.is_def {
            push(
                ViewScope::AdHocRoot(act.id.clone()),
                &act.id,
                ViewKind::ActionFlow,
                &act.name,
                &mut other,
            );
        }
    }
    for st in graph.states.values() {
        if !user_files.contains(&st.span.file) {
            continue;
        }
        let has_children = graph
            .states
            .keys()
            .any(|k| k.as_str().starts_with(&format!("{}::", st.id.as_str())));
        let has_transitions = graph.transitions.iter().any(|t| t.owner_scope == st.id);
        if !st.children.is_empty()
            || has_children
            || st.is_def
            || st.entry_action.is_some()
            || has_transitions
        {
            push(
                ViewScope::AdHocRoot(st.id.clone()),
                &st.id,
                ViewKind::StateTransition,
                &st.name,
                &mut other,
            );
        }
    }
    for seq in graph.sequences.values() {
        if user_files.contains(&seq.span.file)
            && (!seq.lifelines.is_empty() || !seq.messages.is_empty())
        {
            push(
                ViewScope::AdHocRoot(seq.id.clone()),
                &seq.id,
                ViewKind::Sequence,
                &seq.name,
                &mut other,
            );
        }
    }

    general.extend(other);
    general
}

fn export_single_workspace(
    src_root: &Path,
    out_dir: &Path,
    spec: &CompareWorkspaceSpec,
    pkg_to_file: &BTreeMap<String, PathBuf>,
    upstream_parse_files: &BTreeSet<String>,
) -> ManifestWorkspace {
    let (files, user_files) = load_workspace_with_imports(src_root, spec, pkg_to_file);
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let mut parse_errors = Vec::new();
    let mut upstream_parse_errors = Vec::new();
    for diag in &graph.diagnostics {
        if diag.severity == DiagnosticSeverity::Error && !diag.is_lint && diag.rule.is_none() {
            let entry = format!("{}:{}: {}", diag.span.file, diag.span.start, diag.message);
            if upstream_parse_files.contains(&diag.span.file) {
                upstream_parse_errors.push(entry);
            } else {
                parse_errors.push(entry);
            }
        }
    }

    let semantic_element_count = graph
        .semantic
        .elements
        .values()
        .filter(|e| user_files.contains(&e.span.file))
        .count();

    let ws_svg_dir = out_dir.join("syssur_svgs").join(&spec.slug);
    if ws_svg_dir.exists() {
        let _ = std::fs::remove_dir_all(&ws_svg_dir);
    }
    std::fs::create_dir_all(&ws_svg_dir)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", ws_svg_dir.display()));

    let ordered_scenes = collect_ordered_scenes(&graph, &user_files);
    let mut svg_errors = Vec::new();
    let mut manifest_scenes = Vec::with_capacity(ordered_scenes.len());

    let opts = SvgOptions {
        theme: ExportTheme::Light,
        ..SvgOptions::default()
    };

    for (idx, (scope_id, view_kind, scene)) in ordered_scenes.into_iter().enumerate() {
        let svg = export_svg(&scene, &opts);
        if let Err(err) = parse_svg_tree(&svg, None) {
            svg_errors.push(format!("{} ({view_kind}): {err}", scene.title));
        }
        let safe_title = slugify(&scene.title);
        let file_name = format!("{idx:02}_{view_kind}_{safe_title}.svg");
        let full_svg_path = ws_svg_dir.join(&file_name);
        std::fs::write(&full_svg_path, svg.as_bytes())
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", full_svg_path.display()));
        let svg_rel_path = format!("syssur_svgs/{}/{file_name}", spec.slug);

        let nodes: Vec<ManifestNode> = scene
            .input
            .nodes
            .iter()
            .map(|n| {
                let key = n.path.canonical_key();
                let meta = scene.meta.get(&key);
                ManifestNode {
                    key,
                    label: n.label.clone(),
                    shape: format!("{:?}", n.shape),
                    stereotype: meta.map(|m| m.stereotype.clone()).unwrap_or_default(),
                    is_def: meta.is_some_and(|m| m.is_def),
                    members: meta.map(|m| m.attributes.clone()).unwrap_or_default(),
                    ports: n.ports.iter().map(|p| p.name.clone()).collect(),
                }
            })
            .collect();

        let edges: Vec<ManifestEdge> = scene
            .input
            .edges
            .iter()
            .map(|e| ManifestEdge {
                source: e.source_node.canonical_key(),
                target: e.target_node.canonical_key(),
                kind: format!("{:?}", e.kind),
                label: e.label.clone().unwrap_or_default(),
            })
            .collect();

        manifest_scenes.push(ManifestScene {
            title: scene.title,
            view_kind,
            scope_id,
            svg_rel_path,
            node_count: nodes.len(),
            edge_count: edges.len(),
            nodes,
            edges,
        });
    }

    ManifestWorkspace {
        id: spec.id.clone(),
        slug: spec.slug.clone(),
        category: spec.category.clone(),
        reference_svg: spec.ref_svg_rel.clone(),
        reference_puml: spec.ref_puml_rel.clone(),
        sysml_files: spec.sysml_rel_files.clone(),
        semantic_element_count,
        parse_errors,
        upstream_parse_errors,
        svg_errors,
        scenes: manifest_scenes,
    }
}

#[test]
#[ignore]
fn export_omg_examples_for_visual_compare() {
    let base = release_dir();
    let src_root = base.join("sysml/src");
    let examples_root = src_root.join("examples");
    let diagrams_root = examples_root.join("diagrams");
    assert!(
        diagrams_root.is_dir(),
        "OMG diagrams directory not found at {}",
        diagrams_root.display()
    );

    let filter = std::env::var("SYSSUR_OMG_FILTER")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let specs = discover_workspaces(&src_root, &examples_root, &diagrams_root, filter.as_deref());
    assert!(
        !specs.is_empty(),
        "no OMG example workspaces discovered under {}",
        diagrams_root.display()
    );

    let out_dir = output_dir();
    std::fs::create_dir_all(&out_dir)
        .unwrap_or_else(|e| panic!("failed to create {}: {e}", out_dir.display()));

    let upstream = load_upstream_gaps();
    let upstream_parse_files: BTreeSet<String> = upstream.parse_error_files.into_iter().collect();
    let pkg_to_file = build_pkg_index(&examples_root);

    let mut workspaces = Vec::with_capacity(specs.len());
    let mut total_scenes = 0usize;
    let mut total_svg_errors = 0usize;

    for spec in &specs {
        let ws = export_single_workspace(
            &src_root,
            &out_dir,
            spec,
            &pkg_to_file,
            &upstream_parse_files,
        );
        total_scenes += ws.scenes.len();
        total_svg_errors += ws.svg_errors.len();
        workspaces.push(ws);
    }

    let manifest = CompareManifest {
        release_dir: to_slash(&base),
        total_workspaces: workspaces.len(),
        total_scenes,
        total_svg_errors,
        workspaces,
    };

    let manifest_path = out_dir.join("syssur_manifest.json");
    let json = serde_json::to_string_pretty(&manifest).expect("serialize syssur_manifest.json");
    std::fs::write(&manifest_path, json).expect("write syssur_manifest.json");

    eprintln!(
        "Exported {} workspaces ({} scenes, {} SVG errors) -> {}",
        manifest.total_workspaces,
        manifest.total_scenes,
        manifest.total_svg_errors,
        manifest_path.display()
    );

    assert_eq!(total_svg_errors, 0, "SVG export errors detected");
    assert!(!manifest.workspaces.is_empty());
}
