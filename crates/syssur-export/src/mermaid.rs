use crate::{DiagramScene, NodeMeta};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use syssur_layout::{LayoutDirection, LayoutNodeSpec, NodeShape, PositionedNode};
use syssur_model::RelationshipKind;
use syssur_model::ViewKind;

fn sanitize_mermaid_id(raw: &str, idx: usize, used: &mut BTreeSet<String>) -> String {
    let mut base: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if base.is_empty()
        || !base.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        || matches!(
            base.to_ascii_lowercase().as_str(),
            "end"
                | "subgraph"
                | "graph"
                | "flowchart"
                | "direction"
                | "style"
                | "class"
                | "click"
                | "call"
                | "state"
                | "note"
                | "participant"
                | "actor"
        )
    {
        base = format!("n_{idx}_{base}");
    }
    let mut cand = base.clone();
    let mut n = 2usize;
    while !used.insert(cand.clone()) {
        cand = format!("{base}_{n}");
        n += 1;
    }
    cand
}

fn escape_mermaid_label(s: &str) -> String {
    s.replace('"', "'")
        .replace('#', "#35;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn build_id_map(scene: &DiagramScene) -> BTreeMap<String, String> {
    let mut used = BTreeSet::new();
    let mut map = BTreeMap::new();
    for (idx, (key, node)) in scene.layout.nodes.iter().enumerate() {
        let id = sanitize_mermaid_id(&node.label, idx, &mut used);
        map.insert(key.clone(), id);
    }
    map
}

fn format_node_title(node: &PositionedNode, meta: Option<&NodeMeta>) -> String {
    let mut title = match (
        meta.and_then(|m| m.type_name.as_deref()),
        meta.and_then(|m| m.specializes.as_deref()),
    ) {
        (Some(tn), _) => format!("{} : {tn}", node.label),
        (None, Some(sp)) => format!("{} :> {sp}", node.label),
        (None, None) => node.label.clone(),
    };
    if let Some(mult) = meta.and_then(|m| m.multiplicity) {
        title.push_str(&format!(" [{mult}]"));
    }
    title
}

pub fn export_mermaid(scene: &DiagramScene) -> String {
    let mut out = String::with_capacity(2048);
    let ids = build_id_map(scene);

    match scene.view_kind {
        ViewKind::Sequence => export_sequence(&mut out, scene, &ids),
        ViewKind::StateTransition => export_state(&mut out, scene, &ids),
        ViewKind::ActionFlow => export_action_flow(&mut out, scene, &ids),
        ViewKind::General
        | ViewKind::Interconnection
        | ViewKind::Geometry
        | ViewKind::Grid
        | ViewKind::Browser => export_structural(&mut out, scene, &ids),
    }

    out
}

fn build_edge_endpoints(scene: &DiagramScene) -> BTreeMap<&str, (String, String)> {
    scene
        .input
        .edges
        .iter()
        .map(|e| {
            (
                e.id.as_str(),
                (e.source_node.canonical_key(), e.target_node.canonical_key()),
            )
        })
        .collect()
}

fn export_sequence(out: &mut String, scene: &DiagramScene, ids: &BTreeMap<String, String>) {
    out.push_str("sequenceDiagram\n");
    let endpoints = build_edge_endpoints(scene);
    let mut participants: Vec<(&String, &PositionedNode)> = scene
        .layout
        .nodes
        .iter()
        .filter(|(_, n)| n.shape == NodeShape::Lifeline)
        .collect();
    if participants.is_empty() {
        participants = scene.layout.nodes.iter().collect();
    }
    participants.sort_by(|(_, a), (_, b)| a.rect.x.total_cmp(&b.rect.x));

    for (key, node) in &participants {
        if let Some(id) = ids.get(*key) {
            let title = format_node_title(node, scene.meta.get(*key));
            let _ = writeln!(
                out,
                "    participant {id} as {}",
                escape_mermaid_label(&title)
            );
        }
    }

    let mut edges: Vec<_> = scene.layout.edges.iter().collect();
    edges.sort_by(|a, b| {
        let ay = a.waypoints.first().map_or(0.0, |p| p.y);
        let by = b.waypoints.first().map_or(0.0, |p| p.y);
        ay.total_cmp(&by)
    });
    for edge in edges {
        let Some((sk, tk)) = endpoints.get(edge.id.as_str()) else {
            continue;
        };
        if let (Some(src), Some(dst)) = (ids.get(sk), ids.get(tk)) {
            let arrow = if edge.kind == RelationshipKind::Succession {
                "-->>"
            } else {
                "->>"
            };
            let lbl = edge.label.as_deref().unwrap_or("message");
            let _ = writeln!(out, "    {src}{arrow}{dst}: {}", escape_mermaid_label(lbl));
        }
    }
}

fn export_state(out: &mut String, scene: &DiagramScene, ids: &BTreeMap<String, String>) {
    out.push_str("stateDiagram-v2\n");
    let dir_kw = if scene.direction == LayoutDirection::LeftToRight {
        "LR"
    } else {
        "TB"
    };
    let _ = writeln!(out, "    direction {dir_kw}");

    let mut children_by_parent: BTreeMap<Option<String>, Vec<&LayoutNodeSpec>> = BTreeMap::new();
    for spec in &scene.input.nodes {
        let p = spec.parent.as_ref().map(|p| p.canonical_key());
        children_by_parent.entry(p).or_default().push(spec);
    }

    fn emit_state_scope(
        out: &mut String,
        parent: Option<&str>,
        indent: usize,
        scene: &DiagramScene,
        ids: &BTreeMap<String, String>,
        children_by_parent: &BTreeMap<Option<String>, Vec<&LayoutNodeSpec>>,
    ) {
        let pad = " ".repeat(indent);
        let Some(children) = children_by_parent.get(&parent.map(str::to_string)) else {
            return;
        };
        for spec in children {
            let key = spec.path.canonical_key();
            let Some(node) = scene.layout.nodes.get(&key) else {
                continue;
            };
            if matches!(node.shape, NodeShape::StartCircle | NodeShape::DoneBullseye) {
                continue;
            }
            let Some(id) = ids.get(&key) else {
                continue;
            };
            let meta = scene.meta.get(&key);
            let title = format_node_title(node, meta);
            let has_children = children_by_parent.contains_key(&Some(key.clone()));
            if has_children {
                let _ = writeln!(
                    out,
                    r#"{pad}state "{}" as {id} {{"#,
                    escape_mermaid_label(&title)
                );
                emit_state_scope(out, Some(&key), indent + 4, scene, ids, children_by_parent);
                let _ = writeln!(out, "{pad}}}");
            } else {
                let _ = writeln!(
                    out,
                    r#"{pad}state "{}" as {id}"#,
                    escape_mermaid_label(&title)
                );
                if let Some(m) = meta {
                    for attr in m.attributes.iter().take(6) {
                        let _ = writeln!(out, "{pad}{id} : {}", escape_mermaid_label(attr));
                    }
                }
            }
        }
    }

    emit_state_scope(out, None, 4, scene, ids, &children_by_parent);

    let endpoints = build_edge_endpoints(scene);
    for edge in &scene.layout.edges {
        let Some((sk, tk)) = endpoints.get(edge.id.as_str()) else {
            continue;
        };
        let src_str = match scene.layout.nodes.get(sk) {
            Some(n) if matches!(n.shape, NodeShape::StartCircle | NodeShape::DoneBullseye) => {
                "[*]".to_string()
            }
            _ => match ids.get(sk) {
                Some(id) => id.clone(),
                None => continue,
            },
        };
        let dst_str = match scene.layout.nodes.get(tk) {
            Some(n) if matches!(n.shape, NodeShape::StartCircle | NodeShape::DoneBullseye) => {
                "[*]".to_string()
            }
            _ => match ids.get(tk) {
                Some(id) => id.clone(),
                None => continue,
            },
        };
        let mut lbl_parts = Vec::new();
        if let Some(ref l) = edge.label {
            lbl_parts.push(l.clone());
        }
        if let Some(ref g) = edge.guard {
            lbl_parts.push(format!("[{g}]"));
        }
        if lbl_parts.is_empty() {
            let _ = writeln!(out, "    {src_str} --> {dst_str}");
        } else {
            let _ = writeln!(
                out,
                "    {src_str} --> {dst_str} : {}",
                escape_mermaid_label(&lbl_parts.join(" "))
            );
        }
    }
}

fn export_action_flow(out: &mut String, scene: &DiagramScene, ids: &BTreeMap<String, String>) {
    let dir_kw = if scene.direction == LayoutDirection::LeftToRight {
        "LR"
    } else {
        "TD"
    };
    let _ = writeln!(out, "flowchart {dir_kw}");

    let mut children_by_parent: BTreeMap<Option<String>, Vec<&LayoutNodeSpec>> = BTreeMap::new();
    for spec in &scene.input.nodes {
        let p = spec.parent.as_ref().map(|p| p.canonical_key());
        children_by_parent.entry(p).or_default().push(spec);
    }

    fn emit_action_scope(
        out: &mut String,
        parent: Option<&str>,
        indent: usize,
        scene: &DiagramScene,
        ids: &BTreeMap<String, String>,
        children_by_parent: &BTreeMap<Option<String>, Vec<&LayoutNodeSpec>>,
    ) {
        let pad = " ".repeat(indent);
        let Some(children) = children_by_parent.get(&parent.map(str::to_string)) else {
            return;
        };
        for spec in children {
            let key = spec.path.canonical_key();
            let Some(node) = scene.layout.nodes.get(&key) else {
                continue;
            };
            let Some(id) = ids.get(&key) else {
                continue;
            };
            let meta = scene.meta.get(&key);
            if children_by_parent.contains_key(&Some(key.clone())) {
                let title = format_node_title(node, meta);
                let _ = writeln!(
                    out,
                    r#"{pad}subgraph {id}["{}"]"#,
                    escape_mermaid_label(&title)
                );
                emit_action_scope(out, Some(&key), indent + 4, scene, ids, children_by_parent);
                let _ = writeln!(out, "{pad}end");
            } else {
                let line = match node.shape {
                    NodeShape::StartCircle => format!(r#"{id}(("start"))"#),
                    NodeShape::DoneBullseye => format!(r#"{id}((("done")))"#),
                    NodeShape::DecideDiamond | NodeShape::MergeDiamond => {
                        format!(r#"{id}{{"{}"}}"#, escape_mermaid_label(&node.label))
                    }
                    NodeShape::ForkJoinBar => {
                        format!(r#"{id}["{}"]"#, escape_mermaid_label(&node.label))
                    }
                    _ => {
                        let title = format_node_title(node, meta);
                        let stereo = meta.map(|m| m.stereotype.as_str()).unwrap_or("«action»");
                        format!(
                            r#"{id}(["{}<br/>{}"])"#,
                            escape_mermaid_label(stereo),
                            escape_mermaid_label(&title)
                        )
                    }
                };
                let _ = writeln!(out, "{pad}{line}");
            }
        }
    }

    emit_action_scope(out, None, 4, scene, ids, &children_by_parent);
    emit_flowchart_edges(out, scene, ids);
}

fn export_structural(out: &mut String, scene: &DiagramScene, ids: &BTreeMap<String, String>) {
    let dir_kw = if scene.direction == LayoutDirection::LeftToRight {
        "LR"
    } else {
        "TB"
    };
    let _ = writeln!(out, "flowchart {dir_kw}");

    let mut children_by_parent: BTreeMap<Option<String>, Vec<&LayoutNodeSpec>> = BTreeMap::new();
    for spec in &scene.input.nodes {
        let p = spec.parent.as_ref().map(|p| p.canonical_key());
        children_by_parent.entry(p).or_default().push(spec);
    }

    fn emit_scope(
        out: &mut String,
        parent: Option<&str>,
        indent: usize,
        scene: &DiagramScene,
        ids: &BTreeMap<String, String>,
        children_by_parent: &BTreeMap<Option<String>, Vec<&LayoutNodeSpec>>,
    ) {
        let pad = " ".repeat(indent);
        let Some(children) = children_by_parent.get(&parent.map(str::to_string)) else {
            return;
        };
        for spec in children {
            let key = spec.path.canonical_key();
            let Some(node) = scene.layout.nodes.get(&key) else {
                continue;
            };
            let Some(id) = ids.get(&key) else {
                continue;
            };
            let meta = scene.meta.get(&key);
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("");
            let title = format_node_title(node, meta);

            if children_by_parent.contains_key(&Some(key.clone())) {
                let hdr = if stereo.is_empty() {
                    title
                } else {
                    format!("{stereo} {title}")
                };
                let _ = writeln!(
                    out,
                    r#"{pad}subgraph {id}["{}"]"#,
                    escape_mermaid_label(&hdr)
                );
                emit_scope(out, Some(&key), indent + 4, scene, ids, children_by_parent);
                let _ = writeln!(out, "{pad}end");
            } else {
                let mut lines = Vec::new();
                if !stereo.is_empty() {
                    lines.push(escape_mermaid_label(stereo));
                }
                lines.push(format!("<b>{}</b>", escape_mermaid_label(&title)));
                if let Some(m) = meta {
                    for item in m.attributes.iter().take(6) {
                        if let Some(sec) = item.strip_prefix("## ") {
                            lines.push(format!("<i>— {} —</i>", escape_mermaid_label(sec)));
                        } else {
                            lines.push(escape_mermaid_label(item));
                        }
                    }
                }
                for p in node.ports.iter().take(4) {
                    lines.push(escape_mermaid_label(&format!("port {}", p.name)));
                }
                let joined = lines.join("<br/>");
                let node_decl = if meta.is_some_and(|m| !m.is_def)
                    && matches!(node.shape, NodeShape::PartBlock | NodeShape::GenericElement)
                {
                    format!(r#"{id}("{joined}")"#)
                } else {
                    format!(r#"{id}["{joined}"]"#)
                };
                let _ = writeln!(out, "{pad}{node_decl}");
            }
        }
    }

    emit_scope(out, None, 4, scene, ids, &children_by_parent);
    emit_flowchart_edges(out, scene, ids);
}

fn emit_flowchart_edges(out: &mut String, scene: &DiagramScene, ids: &BTreeMap<String, String>) {
    let container_keys: BTreeSet<String> = scene
        .input
        .nodes
        .iter()
        .filter_map(|n| n.parent.as_ref().map(|p| p.canonical_key()))
        .collect();

    let endpoints = build_edge_endpoints(scene);
    for edge in &scene.layout.edges {
        let Some((sk, tk)) = endpoints.get(edge.id.as_str()) else {
            continue;
        };
        if container_keys.contains(sk) && container_keys.contains(tk) {
            continue;
        }
        let (Some(src), Some(dst)) = (ids.get(sk), ids.get(tk)) else {
            continue;
        };
        let mut lbl_parts = Vec::new();
        if let Some(ref l) = edge.label {
            lbl_parts.push(l.clone());
        }
        if let Some(ref g) = edge.guard {
            lbl_parts.push(format!("[{g}]"));
        }
        let arrow = match edge.kind {
            RelationshipKind::Dependency
            | RelationshipKind::Import
            | RelationshipKind::Expose
            | RelationshipKind::Satisfy
            | RelationshipKind::Verify
            | RelationshipKind::Annotation
            | RelationshipKind::Derivation
            | RelationshipKind::Refinement
            | RelationshipKind::Succession => "-.->",
            RelationshipKind::Connection
            | RelationshipKind::Interface
            | RelationshipKind::Binding => "---",
            RelationshipKind::Flow
            | RelationshipKind::SuccessionFlow
            | RelationshipKind::Causation => "==>",
            _ => "-->",
        };
        if lbl_parts.is_empty() {
            let _ = writeln!(out, "    {src} {arrow} {dst}");
        } else {
            let lbl = escape_mermaid_label(&lbl_parts.join(" "));
            let _ = writeln!(out, r#"    {src} {arrow}|"{lbl}"| {dst}"#);
        }
    }
}
