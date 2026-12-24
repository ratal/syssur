//! SysML v2 `views.sysml` + `@DiagramLayout` (`v2` absolute anchoring) emitter
//! for diagrams extracted from Cameo/MagicDraw, Enterprise Architect, and Eclipse Papyrus.

use crate::report::{MigrationEntry, MigrationVerdict};
use crate::transform::{format_v2_name, EmitCtx};
use crate::v1_ir::{V1Diagram, V1DiagramKind, V1Kind};
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;

// Formatting into String is infallible; ignored fmt results below are intentional.
use syssur_layout::{LayoutDirection, LayoutOverrides, Point2};

/// Emits migrated `view <name> : <StandardView>` blocks into `package <Root>Views`
/// (with optional `@DiagramLayout { data = "v2;..."; }` absolute coordinates).
///
/// Returns `Some((pkg_name_v2, package_source_body))` when at least one diagram was emitted.
pub(crate) fn emit_migrated_views_package(
    ctx: &mut EmitCtx<'_>,
    root_raw: &str,
    views_filename: &str,
) -> Option<(String, String)> {
    if !ctx.options.include_diagrams || ctx.v1.diagrams.is_empty() {
        return None;
    }

    let views_pkg_raw = format!("{root_raw}Views");
    let views_pkg_v2 = format_v2_name(&views_pkg_raw);

    let mut imports: BTreeSet<String> = BTreeSet::new();
    imports.insert("StandardViewDefinitions".to_string());

    let mut body = String::new();
    let mut used_view_names: HashSet<String> = HashSet::new();
    let diagrams: Vec<V1Diagram> = ctx.v1.diagrams.clone();

    for (idx, diag) in diagrams.iter().enumerate() {
        let base_name = if diag.name.is_empty() {
            format!("Diagram_{}", idx + 1)
        } else {
            diag.name.clone()
        };
        let mut cand = base_name.clone();
        let mut n = 2usize;
        while !used_view_names.insert(cand.clone()) {
            cand = format!("{base_name}_{n}");
            n += 1;
        }
        let view_v2 = format_v2_name(&cand);
        let std_view = diag.kind.v2_standard_view();

        // Determine `expose` targets:
        // - Prefer diagram owner for behavioral / interconnection views, or resolved diagram nodes.
        let mut exposes: Vec<String> = Vec::new();
        let mut seen_exposes: HashSet<String> = HashSet::new();

        if let Some(ref owner_id) = diag.owner_id {
            if let Some(owner_qn) = ctx.names.qname.get(owner_id).cloned() {
                if let Some(pkg) = ctx.names.top_package.get(owner_id) {
                    imports.insert(format_v2_name(pkg));
                }
                let is_pkg = ctx
                    .v1
                    .get(owner_id)
                    .is_some_and(|e| matches!(e.kind, V1Kind::Model | V1Kind::Package));
                let expr = if is_pkg {
                    format!("{owner_qn}::**")
                } else {
                    owner_qn
                };
                if seen_exposes.insert(expr.clone()) {
                    exposes.push(expr);
                }
            }
        }

        // If no owner resolved (or for BDD/REQ/UC where specific nodes were placed on canvas),
        // expose resolved node qnames when owner wasn't a package wildcard.
        let has_pkg_wildcard = exposes.iter().any(|e| e.ends_with("::**"));
        if !has_pkg_wildcard {
            for node in &diag.nodes {
                if let Some(nqn) = ctx.names.qname.get(&node.element_id).cloned() {
                    if let Some(pkg) = ctx.names.top_package.get(&node.element_id) {
                        imports.insert(format_v2_name(pkg));
                    }
                    // Skip exposing child elements if their owner is already exposed directly.
                    let already_covered =
                        exposes.iter().any(|ex| nqn.starts_with(&format!("{ex}::")));
                    if !already_covered && seen_exposes.insert(nqn.clone()) {
                        exposes.push(nqn);
                    }
                }
            }
        }

        if exposes.is_empty() {
            let root_v2 = format_v2_name(root_raw);
            imports.insert(root_v2.clone());
            exposes.push(format!("{root_v2}::**"));
        }

        // Build `@DiagramLayout` v2 absolute coordinates if `include_layouts` is enabled.
        let layout_dsl = if ctx.options.include_layouts {
            build_v2_layout_dsl(ctx, diag)
        } else {
            None
        };
        let emitted_absolute_layout = layout_dsl.is_some();

        let _ = writeln!(body, "    view {view_v2} : {std_view} {{");
        for ex in &exposes {
            let _ = writeln!(body, "        expose {ex};");
        }
        if let Some(dsl) = layout_dsl {
            let escaped = dsl.replace('\\', "\\\\").replace('"', "\\\"");
            let _ = writeln!(body, "        @DiagramLayout {{ data = \"{escaped}\"; }}");
        }
        let _ = writeln!(body, "    }}");

        ctx.entries.push(MigrationEntry {
            xmi_id: diag.id.clone(),
            source_name: diag.name.clone(),
            source_kind: format!("Diagram ({})", diag.kind.label()),
            stereotypes: Vec::new(),
            verdict: if emitted_absolute_layout && diag.kind != V1DiagramKind::Other {
                MigrationVerdict::Mapped
            } else {
                MigrationVerdict::Approximated
            },
            mapping_rule: "tool:Diagram".to_string(),
            support_level: crate::mapping::rule("tool:Diagram").support_level,
            target_kind: crate::mapping::rule("tool:Diagram").target_kind.clone(),
            limitations: crate::mapping::rule("tool:Diagram").limitations.clone(),
            v2_target: Some(format!("{views_pkg_v2}::{view_v2}")),
            target_file: Some(views_filename.to_string()),
            note: if emitted_absolute_layout {
                format!("Diagram migrated to `{std_view}` with absolute `@DiagramLayout` v2")
            } else {
                format!("Diagram migrated to `{std_view}` without absolute layout metadata")
            },
        });
    }

    let mut full = String::new();
    let _ = writeln!(full, "package {views_pkg_v2} {{");
    for imp in &imports {
        if imp != &views_pkg_v2 {
            let _ = writeln!(full, "    private import {imp}::*;");
        }
    }
    if !body.trim().is_empty() {
        full.push('\n');
        full.push_str(&body);
    }
    let _ = writeln!(full, "}}");

    Some((views_pkg_v2, full))
}

fn default_dir_for_diagram(kind: V1DiagramKind) -> LayoutDirection {
    match kind {
        V1DiagramKind::InternalBlock | V1DiagramKind::Parametric => LayoutDirection::LeftToRight,
        _ => LayoutDirection::TopToBottom,
    }
}

struct ResolvedDiagramNode {
    key: String,
    x: f32,
    y: f32,
    w: Option<f32>,
    h: Option<f32>,
}

fn build_v2_layout_dsl(ctx: &EmitCtx<'_>, diag: &V1Diagram) -> Option<String> {
    let mut resolved_nodes: Vec<ResolvedDiagramNode> = Vec::new();
    for node in &diag.nodes {
        if let Some(qn) = ctx.names.qname.get(&node.element_id) {
            resolved_nodes.push(ResolvedDiagramNode {
                key: qn.clone(),
                x: node.x,
                y: node.y,
                w: node.w,
                h: node.h,
            });
        }
    }
    if resolved_nodes.is_empty() {
        return None;
    }

    // Normalize coordinates to origin `(0, 0)` while preserving exact relative spacing & sizes.
    let min_x = resolved_nodes.iter().map(|n| n.x).fold(f32::MAX, f32::min);
    let min_y = resolved_nodes.iter().map(|n| n.y).fold(f32::MAX, f32::min);

    let default_dir = default_dir_for_diagram(diag.kind);
    let mut overrides = LayoutOverrides {
        direction: Some(default_dir),
        ..LayoutOverrides::default()
    };

    for n in resolved_nodes {
        overrides.node_positions.insert(
            n.key.clone(),
            Point2 {
                x: (n.x - min_x).max(0.0),
                y: (n.y - min_y).max(0.0),
            },
        );
        if let (Some(wv), Some(hv)) = (n.w, n.h) {
            if wv > 1.0 && hv > 1.0 {
                overrides.node_sizes.insert(n.key, (wv, hv));
            }
        }
    }

    for edge in &diag.edges {
        if edge.waypoints.is_empty() {
            continue;
        }
        if let (Some(src_id), Some(dst_id)) = (&edge.source_element_id, &edge.target_element_id) {
            if let (Some(src_qn), Some(dst_qn)) =
                (ctx.names.qname.get(src_id), ctx.names.qname.get(dst_id))
            {
                let edge_key = format!("{src_qn}->{dst_qn}");
                let wps: Vec<Point2> = edge
                    .waypoints
                    .iter()
                    .map(|&(wx, wy)| Point2 {
                        x: (wx - min_x).max(0.0),
                        y: (wy - min_y).max(0.0),
                    })
                    .collect();
                overrides.edge_waypoints.insert(edge_key, wps);
            }
        }
    }

    overrides.to_dsl(default_dir)
}
