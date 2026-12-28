use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use syssur_export::diagram::metaclass_spec::{spec_for_metaclass, MetaclassRole};
use syssur_export::{
    build_scene_for_scope, default_direction_for_view, export_svg, parse_svg_tree, DiagramScene,
    SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_layout::NodeShape;
use syssur_model::{DefinitionGraph, DiagnosticSeverity, ElementId, RelationshipKind, ViewKind};

#[derive(Debug, Default, Deserialize)]
struct UpstreamKnownGaps {
    #[serde(default)]
    parse_error_files: Vec<String>,
}

#[derive(Debug, Clone)]
struct AuditWorkspace {
    suite: String,
    theme: String,
    id: String,
    sysml_files: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ConformanceReport {
    suites: BTreeMap<String, SuiteSummary>,
    by_theme: BTreeMap<String, SuiteSummary>,
    by_clause: BTreeMap<String, ClauseSummary>,
    workspaces: Vec<WorkspaceConformance>,
}

#[derive(Debug, Default, Serialize)]
struct SuiteSummary {
    workspaces: usize,
    pass_workspaces: usize,
    upstream_blocked_workspaces: usize,
    syssur_gap_workspaces: usize,
    parse_errors: usize,
    upstream_parse_errors: usize,
    missing_elements: usize,
    shape_mismatches: usize,
    missing_edges: usize,
    svg_errors: usize,
}

#[derive(Debug, Default, Serialize)]
struct ClauseSummary {
    elements_checked: usize,
    missing_elements: usize,
    shape_mismatches: usize,
}

#[derive(Debug, Serialize)]
struct WorkspaceConformance {
    suite: String,
    theme: String,
    id: String,
    sysml_files: Vec<String>,
    semantic_elements: usize,
    semantic_relationships: usize,
    scenes: usize,
    parse_errors: Vec<String>,
    upstream_parse_errors: Vec<String>,
    missing_elements: Vec<String>,
    shape_mismatches: Vec<String>,
    missing_edges: Vec<String>,
    svg_errors: Vec<String>,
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

fn load_upstream_gaps() -> UpstreamKnownGaps {
    let p = repo_root().join("tools/omg-conformance/upstream_known_gaps.json");
    std::fs::read_to_string(&p)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn collect_sysml_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_sysml_files_recursive(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("sysml") {
            out.push(p);
        }
    }
}

fn discover_suite_workspaces(
    base: &Path,
    suite: &str,
    filter: Option<&str>,
) -> Vec<AuditWorkspace> {
    let suite_dir = base.join("sysml/src").join(suite);
    if !suite_dir.is_dir() {
        return Vec::new();
    }
    let mut all_files = Vec::new();
    collect_sysml_files_recursive(&suite_dir, &mut all_files);

    // Group by parent directory (matches OMG multi-file example/theme packages cleanly).
    let mut by_dir: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for f in all_files {
        if let Some(parent) = f.parent() {
            by_dir.entry(parent.to_path_buf()).or_default().push(f);
        }
    }

    let mut workspaces = Vec::new();
    let src_root = base.join("sysml/src");
    for (dir, files) in by_dir {
        let rel_dir = dir
            .strip_prefix(&suite_dir)
            .unwrap_or(&dir)
            .to_string_lossy()
            .replace('\\', "/");
        let theme = if rel_dir.is_empty() {
            suite.to_string()
        } else {
            rel_dir.split('/').next().unwrap_or(suite).to_string()
        };
        let id = if rel_dir.is_empty() {
            suite.to_string()
        } else {
            format!("{suite}/{rel_dir}")
        };
        // `examples/Simple Tests` holds independent single-file spec unit tests;
        // `SimpleVehicleModel.sysml` is a standalone Annex A duplicate of VehicleDefinitions/Usages.
        let split_per_file = id == "examples/Simple Tests";
        let (standalone, grouped): (Vec<PathBuf>, Vec<PathBuf>) =
            files.into_iter().partition(|f| {
                split_per_file
                    || f.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.contains("SimpleVehicleModel"))
            });
        for f in standalone {
            let stem = f
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("file")
                .to_string();
            let fid = format!("{id}/{stem}");
            if let Some(flt) = filter {
                if !fid.to_ascii_lowercase().contains(flt) {
                    continue;
                }
            }
            let rel = f
                .strip_prefix(&src_root)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            workspaces.push(AuditWorkspace {
                suite: suite.to_string(),
                theme: theme.clone(),
                id: fid,
                sysml_files: vec![rel],
            });
        }
        if !grouped.is_empty() {
            if let Some(flt) = filter {
                if !id.to_ascii_lowercase().contains(flt) {
                    continue;
                }
            }
            let sysml_files: Vec<String> = grouped
                .into_iter()
                .map(|f| {
                    f.strip_prefix(&src_root)
                        .unwrap_or(&f)
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect();
            workspaces.push(AuditWorkspace {
                suite: suite.to_string(),
                theme,
                id,
                sysml_files,
            });
        }
    }
    workspaces
}

fn is_graphical_node_metaclass(metaclass: &str) -> bool {
    let Some(spec) = spec_for_metaclass(metaclass) else {
        return false;
    };
    if spec.role != MetaclassRole::Node {
        return false;
    }
    !matches!(
        metaclass,
        "Definition"
            | "Usage"
            | "ReferenceUsage"
            | "AttributeUsage"
            | "EnumerationUsage"
            | "PortUsage"
            | "EventOccurrenceUsage"
            | "MetadataUsage"
            | "Comment"
            | "Documentation"
            | "TextualRepresentation"
            | "Package"
            | "LibraryPackage"
            | "ConjugatedPortDefinition"
    )
}

fn clause_for_metaclass(metaclass: &str) -> &'static str {
    match metaclass {
        "Dependency" => "8.2.3.3",
        "Comment" | "Documentation" | "TextualRepresentation" => "8.2.3.4",
        "Package" | "LibraryPackage" | "Alias" | "Import" => "8.2.3.5",
        "AttributeDefinition" | "AttributeUsage" => "8.2.3.7",
        "EnumerationDefinition" | "EnumerationUsage" => "8.2.3.8",
        "OccurrenceDefinition" | "OccurrenceUsage" | "EventOccurrenceUsage" => "8.2.3.9",
        "ItemDefinition" | "ItemUsage" => "8.2.3.10",
        "PartDefinition" | "PartUsage" => "8.2.3.11",
        "PortDefinition" | "PortUsage" | "ConjugatedPortDefinition" => "8.2.3.12",
        "ConnectionDefinition" | "ConnectionUsage" | "BindingConnectorAsUsage" => "8.2.3.13",
        "InterfaceDefinition" | "InterfaceUsage" => "8.2.3.14",
        "AllocationDefinition" | "AllocationUsage" => "8.2.3.15",
        "FlowDefinition" | "FlowUsage" | "SuccessionFlowUsage" => "8.2.3.16",
        "ActionDefinition"
        | "ActionUsage"
        | "PerformActionUsage"
        | "AcceptActionUsage"
        | "SendActionUsage"
        | "AssignmentActionUsage"
        | "IfActionUsage"
        | "WhileLoopActionUsage"
        | "ForLoopActionUsage"
        | "TerminateActionUsage"
        | "ForkNode"
        | "JoinNode"
        | "DecisionNode"
        | "MergeNode" => "8.2.3.17",
        "StateDefinition" | "StateUsage" | "ExhibitStateUsage" | "TransitionUsage" => "8.2.3.18",
        "CalculationDefinition" | "CalculationUsage" => "8.2.3.19",
        "ConstraintDefinition" | "ConstraintUsage" | "AssertConstraintUsage" => "8.2.3.20",
        "RequirementDefinition"
        | "RequirementUsage"
        | "SatisfyRequirementUsage"
        | "ConcernDefinition"
        | "ConcernUsage" => "8.2.3.21",
        "CaseDefinition" | "CaseUsage" => "8.2.3.22",
        "AnalysisCaseDefinition" | "AnalysisCaseUsage" => "8.2.3.23",
        "VerificationCaseDefinition" | "VerificationCaseUsage" => "8.2.3.24",
        "UseCaseDefinition" | "UseCaseUsage" | "IncludeUseCaseUsage" => "8.2.3.25",
        "ViewDefinition"
        | "ViewUsage"
        | "ViewpointDefinition"
        | "ViewpointUsage"
        | "RenderingDefinition"
        | "RenderingUsage" => "8.2.3.26",
        "MetadataDefinition" | "MetadataUsage" => "8.2.3.27",
        _ => "8.2.3.6",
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
    // Also build General views for package-less top-level definitions/parts (e.g. Camera.sysml).
    for pd in graph.part_defs.values() {
        if user_files.contains(&pd.span.file) && !pd.id.as_str().contains("::") {
            push_scene(&pd.id, ViewKind::General, &pd.name);
        }
        if !pd.parts.is_empty() || !pd.ports.is_empty() {
            push_scene(&pd.id, ViewKind::Interconnection, &pd.name);
        }
    }
    for p in graph.top_level_parts.values() {
        if user_files.contains(&p.span.file) && !p.id.as_str().contains("::") {
            push_scene(&p.id, ViewKind::General, &p.name);
        }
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
        let has_transitions = graph.transitions.iter().any(|t| t.owner_scope == st.id);
        if !st.children.is_empty()
            || has_children
            || st.is_def
            || st.entry_action.is_some()
            || has_transitions
        {
            push_scene(&st.id, ViewKind::StateTransition, &st.name);
        }
    }
    for seq in graph.sequences.values() {
        push_scene(&seq.id, ViewKind::Sequence, &seq.name);
    }

    scenes
}

fn normalize_semantic_id(raw: &str) -> String {
    let unquoted = raw
        .split("::")
        .map(|segment| segment.trim().trim_matches(['\'', '"']))
        .collect::<Vec<_>>()
        .join("::");
    let without_instance_suffix = unquoted
        .rsplit_once('#')
        .filter(|(_, suffix)| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        .map_or(unquoted.as_str(), |(base, _)| base);
    without_instance_suffix.to_string()
}

fn short_semantic_name(raw: &str) -> String {
    raw.rsplit("::")
        .next()
        .unwrap_or(raw)
        .trim_matches(['\'', '"'])
        .to_string()
}

fn compartment_mentions(entry: &str, target: &str) -> bool {
    let target = short_semantic_name(target);
    let has_bounded_match = entry.match_indices(&target).any(|(start, _)| {
        let before = entry[..start].chars().next_back();
        let after = entry[start + target.len()..].chars().next();
        let is_boundary = |value: Option<char>| {
            value.is_none_or(|character| !character.is_alphanumeric() && character != '_')
        };
        is_boundary(before) && is_boundary(after)
    });
    entry
        .split(|character: char| {
            character.is_whitespace()
                || matches!(
                    character,
                    ':' | '=' | ',' | ';' | '[' | ']' | '(' | ')' | '{' | '}'
                )
        })
        .map(|token| token.trim_matches(['\'', '"']))
        .any(|token| token == target || token.rsplit('.').next().is_some_and(|leaf| leaf == target))
        || has_bounded_match
}

#[test]
fn compartment_mentions_preserve_qualified_and_multiword_features() {
    assert!(compartment_mentions(
        "publish_message.target",
        "publish_message.target"
    ));
    assert!(compartment_mentions(
        "packet data field.user data field : String",
        "packet data field.user data field"
    ));
    assert!(!compartment_mentions(
        "packet data fields",
        "packet data field"
    ));
}

fn semantic_ids_for_scene(
    graph: &DefinitionGraph,
    scene: &DiagramScene,
    by_file: &BTreeMap<String, Vec<&syssur_model::SemanticElement>>,
    by_normalized: &BTreeMap<String, Vec<&syssur_model::SemanticElement>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let input_by_key: BTreeMap<String, &syssur_layout::LayoutNodeSpec> = scene
        .input
        .nodes
        .iter()
        .map(|node| (node.path.canonical_key(), node))
        .collect();

    scene
        .layout
        .nodes
        .iter()
        .filter_map(|(key, node)| {
            let leaf = node.path.leaf()?;
            let input_node = input_by_key.get(key)?;
            let normalized_leaf = normalize_semantic_id(leaf.as_str());
            let exact = graph.semantic.elements.get(leaf).into_iter();
            let normalized = by_normalized.get(&normalized_leaf).into_iter().flatten();
            let source_position = by_file
                .get(&input_node.span.file)
                .into_iter()
                .flatten()
                .filter(|elem| {
                    let position = elem.span.start;
                    input_node.span.start <= position && position <= input_node.span.end
                });
            let ids: BTreeSet<String> = exact
                .chain(normalized.copied())
                .chain(source_position.copied())
                .filter(|elem| {
                    spec_for_metaclass(&elem.metaclass).is_none_or(|spec| {
                        spec.shape == node.shape
                            || (elem.metaclass == "PartUsage"
                                && node.shape == NodeShape::ActorStickFigure
                                && scene
                                    .meta
                                    .get(key)
                                    .is_some_and(|meta| meta.stereotype.contains("actor")))
                    })
                })
                .map(|elem| elem.id.as_str().to_string())
                .collect();
            (!ids.is_empty()).then(|| (key.clone(), ids))
        })
        .collect()
}

fn compartment_semantic_ids_for_scene(
    scene: &DiagramScene,
    by_file: &BTreeMap<String, Vec<&syssur_model::SemanticElement>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let input_by_key: BTreeMap<String, &syssur_layout::LayoutNodeSpec> = scene
        .input
        .nodes
        .iter()
        .map(|node| (node.path.canonical_key(), node))
        .collect();

    scene
        .notation
        .nodes
        .iter()
        .filter_map(|(key, graphical_node)| {
            let input_node = input_by_key.get(key)?;
            let ids = by_file
                .get(&input_node.span.file)
                .into_iter()
                .flatten()
                .filter(|elem| {
                    matches!(
                        elem.metaclass.as_str(),
                        "AttributeUsage" | "PortUsage" | "ReferenceUsage"
                    ) && input_node.span.start <= elem.span.start
                        && elem.span.start <= input_node.span.end
                        && graphical_node.compartments.iter().any(|compartment| {
                            compartment
                                .entries
                                .iter()
                                .chain(compartment.visible_entries.iter())
                                .any(|entry| compartment_mentions(entry, elem.id.as_str()))
                        })
                })
                .map(|elem| elem.id.as_str().to_string())
                .collect::<BTreeSet<_>>();
            (!ids.is_empty()).then(|| (key.clone(), ids))
        })
        .collect()
}

fn audit_workspace(
    src_root: &Path,
    ws: &AuditWorkspace,
    upstream_parse_files: &BTreeSet<String>,
    by_clause: &mut BTreeMap<String, ClauseSummary>,
) -> WorkspaceConformance {
    let mut files = BTreeMap::new();
    for rel in &ws.sysml_files {
        let full = src_root.join(rel);
        let content = std::fs::read_to_string(&full)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", full.display()));
        files.insert(rel.clone(), content);
    }
    // Load sibling imported packages within the same suite (e.g. 4a importing 2a & 3a)
    // so cross-file semantic validation runs with full context while auditing only `user_files`.
    let suite_root = src_root.join(&ws.suite);
    let mut suite_all = Vec::new();
    collect_sysml_files_recursive(&suite_root, &mut suite_all);
    let mut pkg_to_file: BTreeMap<String, PathBuf> = BTreeMap::new();
    for sp in &suite_all {
        if let Ok(txt) = std::fs::read_to_string(sp) {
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
                    let rel = fp
                        .strip_prefix(src_root)
                        .unwrap_or(fp)
                        .to_string_lossy()
                        .replace('\\', "/");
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
    let user_files: BTreeSet<String> = ws.sysml_files.iter().cloned().collect();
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

    let mut svg_errors = Vec::new();
    let scenes = build_workspace_scenes(&graph, &user_files, &mut svg_errors);

    let mut shapes_by_id: BTreeMap<String, Vec<(NodeShape, Option<String>)>> = BTreeMap::new();
    let mut visible_ids: BTreeSet<String> = BTreeSet::new();
    let mut scene_edges: std::collections::HashSet<(String, String, RelationshipKind)> =
        std::collections::HashSet::new();
    let mut compartment_memberships: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    let mut scene_node_sets: Vec<BTreeSet<String>> = Vec::new();
    let semantic_by_file: BTreeMap<String, Vec<&syssur_model::SemanticElement>> = graph
        .semantic
        .elements
        .values()
        .fold(BTreeMap::new(), |mut out, element| {
            out.entry(element.span.file.clone())
                .or_default()
                .push(element);
            out
        });
    let semantic_by_normalized: BTreeMap<String, Vec<&syssur_model::SemanticElement>> = graph
        .semantic
        .elements
        .values()
        .fold(BTreeMap::new(), |mut out, element| {
            out.entry(normalize_semantic_id(element.id.as_str()))
                .or_default()
                .push(element);
            out
        });
    let membership_relationships_by_source: BTreeMap<
        String,
        Vec<&syssur_model::SemanticRelationship>,
    > = graph
        .semantic
        .relationships
        .iter()
        .filter(|relationship| relationship.kind == RelationshipKind::Membership)
        .fold(BTreeMap::new(), |mut out, relationship| {
            out.entry(relationship.source.clone())
                .or_default()
                .push(relationship);
            out
        });
    let user_membership_relationships_by_file: BTreeMap<
        String,
        Vec<&syssur_model::SemanticRelationship>,
    > = graph
        .semantic
        .relationships
        .iter()
        .filter(|relationship| relationship.kind == RelationshipKind::Membership)
        .filter_map(|relationship| {
            let source = graph
                .semantic
                .elements
                .get(&ElementId::new(&relationship.source))?;
            user_files
                .contains(&source.span.file)
                .then_some((source.span.file.clone(), relationship))
        })
        .fold(BTreeMap::new(), |mut out, (file, relationship)| {
            out.entry(file).or_default().push(relationship);
            out
        });
    let referenced_targets_by_source: BTreeMap<String, Vec<String>> = graph
        .semantic
        .relationships
        .iter()
        .filter(|relationship| relationship.kind == RelationshipKind::ReferenceSubsetting)
        .fold(BTreeMap::new(), |mut out, relationship| {
            out.entry(relationship.source.clone())
                .or_default()
                .push(relationship.target.clone());
            out
        });
    let compartment_semantic_by_file: BTreeMap<String, Vec<&syssur_model::SemanticElement>> = graph
        .semantic
        .elements
        .values()
        .filter(|element| membership_relationships_by_source.contains_key(element.id.as_str()))
        .fold(BTreeMap::new(), |mut out, element| {
            out.entry(element.span.file.clone())
                .or_default()
                .push(element);
            out
        });

    for scene in &scenes {
        let semantic_ids =
            semantic_ids_for_scene(&graph, scene, &semantic_by_file, &semantic_by_normalized);
        let mut compartment_semantic_ids =
            compartment_semantic_ids_for_scene(scene, &compartment_semantic_by_file);
        for input_node in &scene.input.nodes {
            let Some(owner_ids) = semantic_ids.get(&input_node.path.canonical_key()) else {
                continue;
            };
            for owner in owner_ids {
                for relationship in membership_relationships_by_source
                    .get(owner)
                    .into_iter()
                    .flatten()
                {
                    if input_node
                        .ports
                        .iter()
                        .any(|port| short_semantic_name(&relationship.target) == port.name)
                        && graph
                            .semantic
                            .elements
                            .get(&ElementId::new(&relationship.target))
                            .is_some_and(|element| element.metaclass == "PortUsage")
                    {
                        compartment_semantic_ids
                            .entry(input_node.path.canonical_key())
                            .or_default()
                            .insert(relationship.target.clone());
                    }
                }
            }
        }
        let mut this_scene_ids = BTreeSet::new();
        for (key, node) in &scene.layout.nodes {
            let stereo = scene.meta.get(key).map(|m| m.stereotype.clone());
            let exact_id = node.path.canonical_key();
            shapes_by_id
                .entry(exact_id.clone())
                .or_default()
                .push((node.shape, stereo.clone()));
            visible_ids.insert(exact_id.clone());
            this_scene_ids.insert(exact_id);
            if let Some(ids) = semantic_ids.get(key) {
                for id in ids {
                    shapes_by_id
                        .entry(id.clone())
                        .or_default()
                        .push((node.shape, stereo.clone()));
                    visible_ids.insert(id.clone());
                    this_scene_ids.insert(id.clone());
                }
            }
        }
        for node in scene.input.nodes.iter() {
            let Some(parent) = node.parent.as_ref() else {
                continue;
            };
            let parent_key = parent.canonical_key();
            let child_key = node.path.canonical_key();
            let sources = semantic_ids
                .get(&parent_key)
                .into_iter()
                .flatten()
                .chain(std::iter::once(&parent_key));
            let targets = semantic_ids
                .get(&child_key)
                .into_iter()
                .flatten()
                .chain(std::iter::once(&child_key));
            for source in sources {
                for target in targets.clone() {
                    scene_edges.insert((
                        source.clone(),
                        target.clone(),
                        RelationshipKind::Membership,
                    ));
                }
            }
        }
        for (key, graphical_node) in &scene.notation.nodes {
            if let Some(input_node) = scene
                .input
                .nodes
                .iter()
                .find(|node| node.path.canonical_key() == *key)
            {
                for relationship in user_membership_relationships_by_file
                    .get(&input_node.span.file)
                    .into_iter()
                    .flatten()
                {
                    let Some(source) = graph
                        .semantic
                        .elements
                        .get(&ElementId::new(&relationship.source))
                    else {
                        continue;
                    };
                    if input_node.span.start > source.span.start
                        || source.span.start > input_node.span.end
                    {
                        continue;
                    }
                    let qualified = format!(
                        "{}.{}",
                        short_semantic_name(&relationship.source),
                        short_semantic_name(&relationship.target)
                    );
                    let represented = graphical_node.compartments.iter().any(|compartment| {
                        compartment
                            .entries
                            .iter()
                            .chain(compartment.visible_entries.iter())
                            .any(|entry| compartment_mentions(entry, &qualified))
                    });
                    if represented {
                        compartment_memberships
                            .insert((relationship.source.clone(), relationship.target.clone()));
                    }
                }
            }
            let source_ids = semantic_ids
                .get(key)
                .into_iter()
                .flatten()
                .chain(compartment_semantic_ids.get(key).into_iter().flatten());
            for source in source_ids {
                for relationship in membership_relationships_by_source
                    .get(source)
                    .into_iter()
                    .flatten()
                {
                    let represented = graphical_node.compartments.iter().any(|compartment| {
                        compartment
                            .entries
                            .iter()
                            .chain(compartment.visible_entries.iter())
                            .any(|entry| {
                                compartment_mentions(entry, &relationship.target)
                                    || referenced_targets_by_source
                                        .get(&relationship.target)
                                        .into_iter()
                                        .flatten()
                                        .any(|target| compartment_mentions(entry, target))
                            })
                            || (relationship.metaclass == "OwningMembership"
                                && graph
                                    .semantic
                                    .elements
                                    .get(&ElementId::new(&relationship.target))
                                    .is_some_and(|target| target.metaclass == "Documentation")
                                && compartment.production == "documentation-compartment")
                    });
                    if represented {
                        scene_edges.insert((
                            relationship.source.clone(),
                            relationship.target.clone(),
                            RelationshipKind::Membership,
                        ));
                        compartment_memberships
                            .insert((relationship.source.clone(), relationship.target.clone()));
                    }
                }
            }
        }
        for input_node in &scene.input.nodes {
            let Some(owner_ids) = semantic_ids.get(&input_node.path.canonical_key()) else {
                continue;
            };
            for port in &input_node.ports {
                for owner in owner_ids {
                    for relationship in membership_relationships_by_source
                        .get(owner)
                        .into_iter()
                        .flatten()
                        .filter(|relationship| {
                            short_semantic_name(&relationship.target) == port.name
                        })
                    {
                        scene_edges.insert((
                            relationship.source.clone(),
                            relationship.target.clone(),
                            RelationshipKind::Membership,
                        ));
                        compartment_memberships
                            .insert((relationship.source.clone(), relationship.target.clone()));
                    }
                }
            }
        }
        let edge_ep_map: BTreeMap<&str, (String, String)> = scene
            .input
            .edges
            .iter()
            .map(|e| {
                (
                    e.id.as_str(),
                    (e.source_node.canonical_key(), e.target_node.canonical_key()),
                )
            })
            .collect();
        for edge in &scene.layout.edges {
            if let Some((sk, tk)) = edge_ep_map.get(edge.id.as_str()) {
                if !sk.is_empty() && !tk.is_empty() {
                    scene_edges.insert((sk.clone(), tk.clone(), edge.kind));
                    for source in semantic_ids
                        .get(sk)
                        .into_iter()
                        .flatten()
                        .chain(std::iter::once(sk))
                    {
                        for target in semantic_ids
                            .get(tk)
                            .into_iter()
                            .flatten()
                            .chain(std::iter::once(tk))
                        {
                            scene_edges.insert((source.clone(), target.clone(), edge.kind));
                        }
                    }
                }
            }
        }
        scene_node_sets.push(this_scene_ids);
    }

    let mut missing_elements = Vec::new();
    let mut shape_mismatches = Vec::new();
    let mut semantic_elements = 0usize;

    for elem in graph.semantic.elements.values() {
        if !user_files.contains(&elem.span.file) {
            continue;
        }
        semantic_elements += 1;
        if !is_graphical_node_metaclass(&elem.metaclass) {
            continue;
        }
        let Some(ref _name) = elem.name else {
            continue;
        };
        let clause = clause_for_metaclass(&elem.metaclass);
        let csum = by_clause.entry(clause.to_string()).or_default();
        csum.elements_checked += 1;

        let exact_id = elem.id.as_str();
        if !visible_ids.contains(exact_id) {
            let is_visible_role_binding =
                graph.generic_elements.get(&elem.id).is_some_and(|element| {
                    matches!(
                        element.kind,
                        syssur_model::SysmlElementKind::Actor
                            | syssur_model::SysmlElementKind::Subject
                            | syssur_model::SysmlElementKind::Stakeholder
                    ) && graph
                        .element_modifiers
                        .get(&elem.id)
                        .and_then(|modifier| modifier.value_expr.as_deref())
                        .is_some_and(|value| {
                            visible_ids.contains(value)
                                || visible_ids
                                    .iter()
                                    .any(|visible| visible.ends_with(&format!("::{value}")))
                        })
                });
            if is_visible_role_binding {
                continue;
            }
            missing_elements.push(format!("{} <<{}>> [{}]", elem.id, elem.metaclass, clause));
            csum.missing_elements += 1;
            continue;
        }
        let shape_candidates = shapes_by_id.get(exact_id);
        if let (Some(spec), Some(actuals)) = (spec_for_metaclass(&elem.metaclass), shape_candidates)
        {
            let has_exact_shape = actuals.iter().any(|(actual, stereotype)| {
                spec.shape == *actual
                    || (elem.metaclass == "PartUsage"
                        && *actual == NodeShape::ActorStickFigure
                        && stereotype
                            .as_deref()
                            .is_some_and(|value| value.contains("actor")))
            });
            if !has_exact_shape {
                let got: Vec<NodeShape> = actuals.iter().map(|(s, _)| *s).collect();
                shape_mismatches.push(format!(
                    "{} <<{}>>: expected {:?}, got {:?} [{}]",
                    elem.id, elem.metaclass, spec.shape, got, clause
                ));
                csum.shape_mismatches += 1;
            }
        }
    }

    let mut missing_edges = Vec::new();
    let mut semantic_relationships = 0usize;
    for rel in &graph.semantic.relationships {
        if !user_files.contains(&rel.span.file) {
            continue;
        }
        semantic_relationships += 1;
        if matches!(
            rel.kind,
            RelationshipKind::Subsetting | RelationshipKind::Redefinition
        ) || matches!(
            rel.metaclass.as_str(),
            "FeatureTyping" | "ConjugatedPortTyping"
        ) {
            continue;
        }
        let sn = rel.source.clone();
        let tn = rel.target.clone();
        if sn.is_empty() || tn.is_empty() || sn == tn {
            continue;
        }
        // Only require an edge if both endpoints are co-visible as nodes in at least one scene.
        let compartment_membership = rel.kind == RelationshipKind::Membership
            && compartment_memberships.contains(&(sn.clone(), tn.clone()));
        let covisible = compartment_membership
            || scene_node_sets
                .iter()
                .any(|s| s.contains(&sn) && s.contains(&tn));
        if !covisible {
            continue;
        }
        let has_edge =
            compartment_membership || scene_edges.contains(&(sn.clone(), tn.clone(), rel.kind));
        let role_membership_as_association =
            matches!(
                rel.metaclass.as_str(),
                "ActorMembership" | "SubjectMembership" | "StakeholderMembership"
            ) && scene_edges.contains(&(sn.clone(), tn.clone(), RelationshipKind::Connection));
        let referenced_semantic_owner_as_edge = graph
            .semantic
            .elements
            .get(&ElementId::new(&rel.source))
            .and_then(|source| {
                let represented_kind = match source.metaclass.as_str() {
                    "RenderingUsage" => RelationshipKind::Dependency,
                    "IncludeUseCaseUsage" => RelationshipKind::Include,
                    _ => return None,
                };
                let owner = source.owner.as_ref()?;
                Some(scene_edges.contains(&(
                    owner.as_str().to_string(),
                    rel.target.clone(),
                    represented_kind,
                )))
            })
            .unwrap_or(false);
        if !has_edge && !role_membership_as_association && !referenced_semantic_owner_as_edge {
            missing_edges.push(format!(
                "{} -> {} ({:?} / {})",
                rel.source, rel.target, rel.kind, rel.metaclass
            ));
        }
    }

    WorkspaceConformance {
        suite: ws.suite.clone(),
        theme: ws.theme.clone(),
        id: ws.id.clone(),
        sysml_files: ws.sysml_files.clone(),
        semantic_elements,
        semantic_relationships,
        scenes: scenes.len(),
        parse_errors,
        upstream_parse_errors,
        missing_elements,
        shape_mismatches,
        missing_edges,
        svg_errors,
    }
}

fn render_markdown(report: &ConformanceReport) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# OMG Language Corpus and Rendering Audit\n");
    let _ = writeln!(md, "## Summary by Suite\n");
    let _ = writeln!(
        md,
        "| Suite | Workspaces | Pass | Upstream Blocked | Syssur Gaps | Parse Err | Upstream Err | Missing Elem | Shape Mismatch | Missing Edge | SVG Err |"
    );
    let _ = writeln!(
        md,
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for (name, s) in &report.suites {
        let _ = writeln!(
            md,
            "| `{name}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            s.workspaces,
            s.pass_workspaces,
            s.upstream_blocked_workspaces,
            s.syssur_gap_workspaces,
            s.parse_errors,
            s.upstream_parse_errors,
            s.missing_elements,
            s.shape_mismatches,
            s.missing_edges,
            s.svg_errors
        );
    }

    let _ = writeln!(md, "\n## Summary by Clause (8.2.3.x)\n");
    let _ = writeln!(
        md,
        "| Clause | Elements Checked | Missing Elements | Shape Mismatches |"
    );
    let _ = writeln!(md, "| --- | ---: | ---: | ---: |");
    for (clause, c) in &report.by_clause {
        let _ = writeln!(
            md,
            "| `{clause}` | {} | {} | {} |",
            c.elements_checked, c.missing_elements, c.shape_mismatches
        );
    }

    let _ = writeln!(md, "\n## Summary by Theme\n");
    let _ = writeln!(
        md,
        "| Theme | Workspaces | Pass | Syssur Gaps | Missing Elem | Shape Mismatch | Missing Edge | Parse Err | Upstream Err |"
    );
    let _ = writeln!(
        md,
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for (theme, s) in &report.by_theme {
        let _ = writeln!(
            md,
            "| `{theme}` | {} | {} | {} | {} | {} | {} | {} | {} |",
            s.workspaces,
            s.pass_workspaces,
            s.syssur_gap_workspaces,
            s.missing_elements,
            s.shape_mismatches,
            s.missing_edges,
            s.parse_errors,
            s.upstream_parse_errors
        );
    }

    let _ = writeln!(md, "\n## Workspaces with Syssur Gaps\n");
    for w in &report.workspaces {
        let has_syssur_gap = !w.parse_errors.is_empty()
            || !w.missing_elements.is_empty()
            || !w.shape_mismatches.is_empty()
            || !w.missing_edges.is_empty()
            || !w.svg_errors.is_empty();
        if !has_syssur_gap {
            continue;
        }
        let _ = writeln!(md, "### `{}`\n", w.id);
        for (lbl, items) in [
            ("parse_errors", &w.parse_errors),
            ("missing_elements", &w.missing_elements),
            ("shape_mismatches", &w.shape_mismatches),
            ("missing_edges", &w.missing_edges),
            ("svg_errors", &w.svg_errors),
        ] {
            if !items.is_empty() {
                let _ = writeln!(md, "- **{lbl}** ({}):", items.len());
                for item in items.iter().take(20) {
                    let _ = writeln!(md, "  - `{item}`");
                }
            }
        }
        let _ = writeln!(md);
    }
    md
}

#[test]
#[ignore]
fn omg_conformance_audit_strict() {
    let base = release_dir();
    let src_root = base.join("sysml/src");
    assert!(
        src_root.is_dir(),
        "SysML-v2-Release not found at {}",
        base.display()
    );

    let suite_env = std::env::var("SYSSUR_OMG_SUITE").unwrap_or_else(|_| "validation".to_string());
    let filter = std::env::var("SYSSUR_OMG_FILTER")
        .ok()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let suites_to_run: Vec<&str> = match suite_env.as_str() {
        "all" => vec!["validation", "training", "examples"],
        "validation" => vec!["validation"],
        "training" => vec!["training"],
        "examples" => vec!["examples"],
        other => {
            panic!("unknown SYSSUR_OMG_SUITE='{other}' (expected validation|training|examples|all)")
        }
    };

    let upstream = load_upstream_gaps();
    let upstream_parse_files: BTreeSet<String> = upstream.parse_error_files.into_iter().collect();

    let mut workspaces = Vec::new();
    for s in suites_to_run {
        workspaces.extend(discover_suite_workspaces(&base, s, filter.as_deref()));
    }
    assert!(!workspaces.is_empty(), "no OMG workspaces discovered");

    let mut by_clause: BTreeMap<String, ClauseSummary> = BTreeMap::new();
    let mut results = Vec::with_capacity(workspaces.len());
    for ws in &workspaces {
        results.push(audit_workspace(
            &src_root,
            ws,
            &upstream_parse_files,
            &mut by_clause,
        ));
    }

    let mut suites: BTreeMap<String, SuiteSummary> = BTreeMap::new();
    let mut by_theme: BTreeMap<String, SuiteSummary> = BTreeMap::new();
    let mut total_syssur_gaps = 0usize;
    let mut total_svg_errors = 0usize;

    for r in &results {
        let has_syssur_gap = !r.parse_errors.is_empty()
            || !r.missing_elements.is_empty()
            || !r.shape_mismatches.is_empty()
            || !r.missing_edges.is_empty()
            || !r.svg_errors.is_empty();
        let has_upstream = !r.upstream_parse_errors.is_empty();
        if has_syssur_gap {
            total_syssur_gaps += 1;
        }
        total_svg_errors += r.svg_errors.len();
        for map in [
            suites.entry(r.suite.clone()).or_default(),
            by_theme
                .entry(format!("{}/{}", r.suite, r.theme))
                .or_default(),
        ] {
            map.workspaces += 1;
            if has_syssur_gap {
                map.syssur_gap_workspaces += 1;
            } else if has_upstream {
                map.upstream_blocked_workspaces += 1;
            } else {
                map.pass_workspaces += 1;
            }
            map.parse_errors += r.parse_errors.len();
            map.upstream_parse_errors += r.upstream_parse_errors.len();
            map.missing_elements += r.missing_elements.len();
            map.shape_mismatches += r.shape_mismatches.len();
            map.missing_edges += r.missing_edges.len();
            map.svg_errors += r.svg_errors.len();
        }
    }

    let report = ConformanceReport {
        suites,
        by_theme,
        by_clause,
        workspaces: results,
    };

    let out_dir = repo_root().join("target/omg-conformance");
    std::fs::create_dir_all(&out_dir).expect("create target/omg-conformance");
    let json_path = out_dir.join("report.json");
    let md_path = out_dir.join("report.md");
    std::fs::write(
        &json_path,
        serde_json::to_string_pretty(&report).expect("serialize conformance report"),
    )
    .expect("write report.json");
    std::fs::write(&md_path, render_markdown(&report)).expect("write report.md");

    for (name, s) in &report.suites {
        eprintln!(
            "OMG conformance [{name}]: {}/{} pass, {} upstream_blocked, {} syssur_gaps (parse_err={}, upstream_err={}, missing_elem={}, shape_mismatch={}, missing_edge={}, svg_err={})",
            s.pass_workspaces,
            s.workspaces,
            s.upstream_blocked_workspaces,
            s.syssur_gap_workspaces,
            s.parse_errors,
            s.upstream_parse_errors,
            s.missing_elements,
            s.shape_mismatches,
            s.missing_edges,
            s.svg_errors,
        );
    }
    eprintln!("Report written to {}", md_path.display());
    assert_eq!(total_svg_errors, 0, "SVG export errors detected");
    assert_eq!(
        total_syssur_gaps,
        0,
        "Strict OMG conformance audit failed on {total_syssur_gaps}/{} workspaces — see {}",
        report.workspaces.len(),
        md_path.display()
    );
}
