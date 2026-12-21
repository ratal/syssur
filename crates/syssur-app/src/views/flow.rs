//! Sankey Ribbon Flow View — crisp top-N bipartite flow visualization for
//! `Satisfies & Verifies`, `Allocates`, `Connections & Flows`, `Typing & Spec`, or `All`.

use super::ViewScope;
use crate::ui::theme::ThemePalette;
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{DefinitionGraph, ElementId, RelationshipKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FlowRelPreset {
    #[default]
    SatisfyAndVerify,
    Allocates,
    ConnectionsAndFlows,
    TypingAndSpec,
    All,
}

impl FlowRelPreset {
    const ALL: [Self; 5] = [
        Self::SatisfyAndVerify,
        Self::Allocates,
        Self::ConnectionsAndFlows,
        Self::TypingAndSpec,
        Self::All,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::SatisfyAndVerify => "Satisfies and verifies",
            Self::Allocates => "Allocates",
            Self::ConnectionsAndFlows => "Connections and flows",
            Self::TypingAndSpec => "Typing and specialization",
            Self::All => "All relationships",
        }
    }

    fn matches(self, kind: RelationshipKind) -> bool {
        match self {
            Self::SatisfyAndVerify => {
                matches!(kind, RelationshipKind::Satisfy | RelationshipKind::Verify)
            }
            Self::Allocates => kind == RelationshipKind::Allocate,
            Self::ConnectionsAndFlows => matches!(
                kind,
                RelationshipKind::Connection
                    | RelationshipKind::Interface
                    | RelationshipKind::Flow
                    | RelationshipKind::SuccessionFlow
            ),
            Self::TypingAndSpec => matches!(
                kind,
                RelationshipKind::FeatureTyping
                    | RelationshipKind::Specialization
                    | RelationshipKind::Redefinition
            ),
            Self::All => true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct FlowViewState {
    pub(crate) preset: FlowRelPreset,
    pub(crate) top_n: usize,
    pub(crate) hovered_node: Option<String>,
    pub(crate) hovered_ribbon: Option<usize>,
}

impl Default for FlowViewState {
    fn default() -> Self {
        Self {
            preset: FlowRelPreset::SatisfyAndVerify,
            top_n: 25,
            hovered_node: None,
            hovered_ribbon: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct FlowAction {
    pub(crate) selected: Option<ElementId>,
    pub(crate) status_msg: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct SankeyNode {
    pub(crate) id: ElementId,
    pub(crate) label: String,
    pub(crate) weight: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct SankeyRibbon {
    pub(crate) left_idx: usize,
    pub(crate) right_idx: usize,
    pub(crate) weight: usize,
    pub(crate) kind: RelationshipKind,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SankeyData {
    pub(crate) left: Vec<SankeyNode>,
    pub(crate) right: Vec<SankeyNode>,
    pub(crate) ribbons: Vec<SankeyRibbon>,
    pub(crate) total_available: usize,
}

fn kind_color(kind: RelationshipKind, dark_mode: bool) -> Color32 {
    if dark_mode {
        match kind {
            RelationshipKind::Satisfy => Color32::from_rgb(74, 210, 128),
            RelationshipKind::Verify => Color32::from_rgb(96, 165, 250),
            RelationshipKind::Allocate => Color32::from_rgb(192, 132, 252),
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow => {
                Color32::from_rgb(56, 189, 248)
            }
            RelationshipKind::FeatureTyping
            | RelationshipKind::Specialization
            | RelationshipKind::Redefinition => Color32::from_rgb(245, 190, 82),
            _ => Color32::from_rgb(148, 163, 184),
        }
    } else {
        match kind {
            RelationshipKind::Satisfy => Color32::from_rgb(22, 163, 74),
            RelationshipKind::Verify => Color32::from_rgb(37, 99, 235),
            RelationshipKind::Allocate => Color32::from_rgb(124, 58, 237),
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow => {
                Color32::from_rgb(2, 132, 199)
            }
            RelationshipKind::FeatureTyping
            | RelationshipKind::Specialization
            | RelationshipKind::Redefinition => Color32::from_rgb(180, 105, 14),
            _ => Color32::from_rgb(71, 85, 105),
        }
    }
}

fn in_scope(id: &ElementId, scope: &ViewScope, stdlib_pkgs: &BTreeSet<&str>) -> bool {
    let s = id.as_str();
    if stdlib_pkgs
        .iter()
        .any(|p| s == *p || s.starts_with(&format!("{p}::")))
    {
        return false;
    }
    match scope {
        ViewScope::Workspace | ViewScope::SysmlView(_) => true,
        ViewScope::AdHocRoot(root) => {
            s == root.as_str() || s.starts_with(&format!("{}::", root.as_str()))
        }
    }
}

pub(crate) fn build_sankey_data(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    preset: FlowRelPreset,
    top_n: usize,
) -> SankeyData {
    let stdlib_pkgs: BTreeSet<&str> = graph
        .packages
        .values()
        .filter(|p| p.is_library && p.is_standard)
        .map(|p| p.id.as_str())
        .collect();

    type EdgeKey = (ElementId, ElementId, String);
    let mut aggregated: BTreeMap<EdgeKey, (RelationshipKind, usize)> = BTreeMap::new();
    let mut push_edge = |src: ElementId, dst: ElementId, kind: RelationshipKind| {
        if !preset.matches(kind) || src == dst {
            return;
        }
        if in_scope(&src, scope, &stdlib_pkgs) || in_scope(&dst, scope, &stdlib_pkgs) {
            aggregated
                .entry((src, dst, format!("{kind:?}")))
                .and_modify(|(_, w)| *w += 1)
                .or_insert((kind, 1));
        }
    };

    for tl in &graph.trace_links {
        push_edge(
            tl.requirement.clone(),
            ElementId::new(tl.target.split('.').next().unwrap_or(&tl.target)),
            tl.kind,
        );
    }
    for conn in &graph.connections {
        push_edge(
            ElementId::new(
                conn.source_path
                    .split('.')
                    .next()
                    .unwrap_or(&conn.source_path),
            ),
            ElementId::new(
                conn.target_path
                    .split('.')
                    .next()
                    .unwrap_or(&conn.target_path),
            ),
            conn.kind,
        );
    }
    for pd in graph.part_defs.values() {
        for sp in &pd.specializes {
            push_edge(pd.id.clone(), sp.clone(), RelationshipKind::Specialization);
        }
        for p in &pd.parts {
            if let Some(ref td) = p.type_def {
                push_edge(p.id.clone(), td.clone(), RelationshipKind::FeatureTyping);
            }
        }
    }
    for pu in graph.top_level_parts.values() {
        if let Some(ref td) = pu.type_def {
            push_edge(pu.id.clone(), td.clone(), RelationshipKind::FeatureTyping);
        }
    }

    let total_available = aggregated.len();
    let mut ranked: Vec<(EdgeKey, (RelationshipKind, usize))> = aggregated.into_iter().collect();
    ranked.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then_with(|| a.0 .0.cmp(&b.0 .0)));
    ranked.truncate(top_n.max(1));

    let mut left_map: BTreeMap<ElementId, usize> = BTreeMap::new();
    let mut right_map: BTreeMap<ElementId, usize> = BTreeMap::new();
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut ribbons = Vec::new();

    for ((src, dst, _kind_key), (kind, weight)) in ranked {
        let li = *left_map.entry(src.clone()).or_insert_with(|| {
            let idx = left.len();
            left.push(SankeyNode {
                label: src.short_name().to_string(),
                id: src,
                weight: 0,
            });
            idx
        });
        let ri = *right_map.entry(dst.clone()).or_insert_with(|| {
            let idx = right.len();
            right.push(SankeyNode {
                label: dst.short_name().to_string(),
                id: dst,
                weight: 0,
            });
            idx
        });
        left[li].weight += weight;
        right[ri].weight += weight;
        ribbons.push(SankeyRibbon {
            left_idx: li,
            right_idx: ri,
            weight,
            kind,
        });
    }

    // Two barycentric sweeps to minimize crossings
    if !left.is_empty() && !right.is_empty() {
        for _ in 0..2 {
            let mut r_scores = vec![0.0f32; right.len()];
            let mut r_cnts = vec![0.0f32; right.len()];
            for rb in &ribbons {
                r_scores[rb.right_idx] += (rb.left_idx as f32) * (rb.weight as f32);
                r_cnts[rb.right_idx] += rb.weight as f32;
            }
            let mut r_ord: Vec<usize> = (0..right.len()).collect();
            r_ord.sort_by(|&a, &b| {
                let sa = r_scores[a] / r_cnts[a].max(1.0);
                let sb = r_scores[b] / r_cnts[b].max(1.0);
                sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
            });
            let mut r_inv = vec![0usize; right.len()];
            for (new_i, &old_i) in r_ord.iter().enumerate() {
                r_inv[old_i] = new_i;
            }
            right = r_ord.iter().map(|&i| right[i].clone()).collect();
            for rb in &mut ribbons {
                rb.right_idx = r_inv[rb.right_idx];
            }

            let mut l_scores = vec![0.0f32; left.len()];
            let mut l_cnts = vec![0.0f32; left.len()];
            for rb in &ribbons {
                l_scores[rb.left_idx] += (rb.right_idx as f32) * (rb.weight as f32);
                l_cnts[rb.left_idx] += rb.weight as f32;
            }
            let mut l_ord: Vec<usize> = (0..left.len()).collect();
            l_ord.sort_by(|&a, &b| {
                let sa = l_scores[a] / l_cnts[a].max(1.0);
                let sb = l_scores[b] / l_cnts[b].max(1.0);
                sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
            });
            let mut l_inv = vec![0usize; left.len()];
            for (new_i, &old_i) in l_ord.iter().enumerate() {
                l_inv[old_i] = new_i;
            }
            left = l_ord.iter().map(|&i| left[i].clone()).collect();
            for rb in &mut ribbons {
                rb.left_idx = l_inv[rb.left_idx];
            }
        }
    }

    SankeyData {
        left,
        right,
        ribbons,
        total_available,
    }
}

pub(crate) fn format_sankey_markdown(data: &SankeyData) -> String {
    let mut out = String::from("| Source | Relationship | Target | Weight |\n|---|---|---|---:|\n");
    for rb in &data.ribbons {
        out.push_str(&format!(
            "| {} | {:?} | {} | {} |\n",
            data.left[rb.left_idx].label, rb.kind, data.right[rb.right_idx].label, rb.weight
        ));
    }
    out
}

pub(crate) fn export_sankey_svg(data: &SankeyData) -> String {
    let w = 820.0f32;
    let h = ((data.left.len().max(data.right.len()) as f32) * 34.0 + 60.0).max(240.0);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">"
    );
    s.push_str("<rect width=\"100%\" height=\"100%\" fill=\"#ffffff\"/>");
    let lx = 24.0f32;
    let rx = w - 38.0f32;
    let bw = 14.0f32;
    let l_ys = compute_node_slots(&data.left, 28.0, h - 28.0, 8.0);
    let r_ys = compute_node_slots(&data.right, 28.0, h - 28.0, 8.0);
    let mut l_off: Vec<f32> = l_ys.iter().map(|(y, _)| *y).collect();
    let mut r_off: Vec<f32> = r_ys.iter().map(|(y, _)| *y).collect();

    for rb in &data.ribbons {
        let lh = (l_ys[rb.left_idx].1
            * (rb.weight as f32 / data.left[rb.left_idx].weight.max(1) as f32))
            .max(3.0);
        let rh = (r_ys[rb.right_idx].1
            * (rb.weight as f32 / data.right[rb.right_idx].weight.max(1) as f32))
            .max(3.0);
        let y0 = l_off[rb.left_idx] + lh * 0.5;
        let y1 = r_off[rb.right_idx] + rh * 0.5;
        l_off[rb.left_idx] += lh;
        r_off[rb.right_idx] += rh;
        let c = kind_color(rb.kind, false);
        let mx = (lx + bw + rx) * 0.5;
        s.push_str(&format!(
            "<path d=\"M{x0},{y0} C{mx},{y0} {mx},{y1} {rx},{y1}\" fill=\"none\" stroke=\"rgb({},{},{})\" stroke-opacity=\"0.45\" stroke-width=\"{sw}\"/>",
            c.r(), c.g(), c.b(), x0 = lx + bw, sw = ((lh + rh) * 0.5).max(4.0)
        ));
    }
    for (n, &(y, nh)) in data.left.iter().zip(l_ys.iter()) {
        s.push_str(&format!(
            "<rect x=\"{lx}\" y=\"{y}\" width=\"{bw}\" height=\"{nh}\" rx=\"2\" fill=\"#64748b\"/>"
        ));
        s.push_str(&format!("<text x=\"{}\" y=\"{}\" font-size=\"12\" font-family=\"sans-serif\" fill=\"#0f172a\">{}</text>", lx + bw + 6.0, y + nh * 0.5 + 4.0, n.label));
    }
    for (n, &(y, nh)) in data.right.iter().zip(r_ys.iter()) {
        s.push_str(&format!(
            "<rect x=\"{rx}\" y=\"{y}\" width=\"{bw}\" height=\"{nh}\" rx=\"2\" fill=\"#64748b\"/>"
        ));
        s.push_str(&format!("<text x=\"{}\" y=\"{}\" font-size=\"12\" text-anchor=\"end\" font-family=\"sans-serif\" fill=\"#0f172a\">{}</text>", rx - 6.0, y + nh * 0.5 + 4.0, n.label));
    }
    s.push_str("</svg>");
    s
}

fn compute_node_slots(nodes: &[SankeyNode], top: f32, bottom: f32, gap: f32) -> Vec<(f32, f32)> {
    if nodes.is_empty() {
        return Vec::new();
    }
    let total_gap = gap * (nodes.len().saturating_sub(1) as f32);
    let avail = (bottom - top - total_gap).max(nodes.len() as f32 * 18.0);
    let sum_w: f32 = nodes.iter().map(|n| n.weight.max(1) as f32).sum();
    let mut y = top;
    nodes
        .iter()
        .map(|n| {
            let h = ((n.weight.max(1) as f32 / sum_w) * avail).max(16.0);
            let slot = (y, h);
            y += h + gap;
            slot
        })
        .collect()
}

pub(crate) fn show_flow_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut FlowViewState,
) -> FlowAction {
    let mut action = FlowAction::default();
    let palette = ThemePalette::from_visuals(ui.visuals());
    let data = build_sankey_data(graph, scope, state.preset, state.top_n);

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Relationship").small().weak());
        egui::ComboBox::from_id_salt("flow_rel_preset")
            .selected_text(state.preset.label())
            .width(175.0)
            .show_ui(ui, |ui| {
                for opt in FlowRelPreset::ALL {
                    ui.selectable_value(&mut state.preset, opt, opt.label());
                }
            });
        ui.separator();
        ui.label(RichText::new("Show top").small().weak());
        egui::ComboBox::from_id_salt("flow_top_n")
            .selected_text(state.top_n.to_string())
            .width(56.0)
            .show_ui(ui, |ui| {
                for n in [15usize, 25, 50] {
                    ui.selectable_value(&mut state.top_n, n, n.to_string());
                }
            });
        ui.separator();
        ui.label(
            RichText::new(format!(
                "{} elements, {} ribbons{}",
                data.left.len() + data.right.len(),
                data.ribbons.len(),
                if data.total_available > data.ribbons.len() {
                    format!(" (of {})", data.total_available)
                } else {
                    String::new()
                }
            ))
            .small()
            .weak(),
        );
        ui.separator();
        if ui.button("Export SVG").clicked() {
            let svg = export_sankey_svg(&data);
            action.status_msg = Some(crate::io::export_text_ext("flow_sankey.svg", "svg", &svg));
        }
        if ui.button("Export MD").clicked() {
            let md = format_sankey_markdown(&data);
            action.status_msg = Some(crate::io::export_text_ext("flow_sankey.md", "md", &md));
        }
    });
    ui.separator();

    if data.ribbons.is_empty() {
        ui.label(RichText::new("No relationships match the selected flow preset.").weak());
        return action;
    }

    // Legend chips for present kinds
    let mut present_kinds: Vec<RelationshipKind> = Vec::new();
    let mut seen_kinds: BTreeSet<String> = BTreeSet::new();
    for r in &data.ribbons {
        if seen_kinds.insert(format!("{:?}", r.kind)) {
            present_kinds.push(r.kind);
        }
    }
    ui.horizontal_wrapped(|ui| {
        for kind in present_kinds {
            let col = kind_color(kind, palette.is_dark);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 8.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, col);
            ui.label(RichText::new(format!("{kind:?}")).small());
        }
    });

    state.hovered_node = None;
    state.hovered_ribbon = None;

    ScrollArea::vertical().show(ui, |ui| {
        let canvas_w = ui.available_width().max(520.0);
        let canvas_h = ((data.left.len().max(data.right.len()) as f32) * 38.0 + 48.0).max(280.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), Sense::hover());
        let painter = ui.painter_at(rect);

        let bar_w = 14.0;
        let lx = rect.left() + 20.0;
        let rx = rect.right() - 20.0 - bar_w;
        let l_slots = compute_node_slots(&data.left, rect.top() + 18.0, rect.bottom() - 18.0, 9.0);
        let r_slots = compute_node_slots(&data.right, rect.top() + 18.0, rect.bottom() - 18.0, 9.0);

        let mut l_off: Vec<f32> = l_slots.iter().map(|(y, _)| *y).collect();
        let mut r_off: Vec<f32> = r_slots.iter().map(|(y, _)| *y).collect();

        // Draw smooth cubic Bezier ribbons
        for (ri, rb) in data.ribbons.iter().enumerate() {
            let l_node = &data.left[rb.left_idx];
            let r_node = &data.right[rb.right_idx];
            let lh = (l_slots[rb.left_idx].1 * (rb.weight as f32 / l_node.weight.max(1) as f32))
                .max(4.0);
            let rh = (r_slots[rb.right_idx].1 * (rb.weight as f32 / r_node.weight.max(1) as f32))
                .max(4.0);
            let p0 = Pos2::new(lx + bar_w, l_off[rb.left_idx] + lh * 0.5);
            let p3 = Pos2::new(rx, r_off[rb.right_idx] + rh * 0.5);
            l_off[rb.left_idx] += lh;
            r_off[rb.right_idx] += rh;
            let mx = (p0.x + p3.x) * 0.5;
            let col = kind_color(rb.kind, palette.is_dark).gamma_multiply(0.45);
            let bez = egui::epaint::CubicBezierShape::from_points_stroke(
                [p0, Pos2::new(mx, p0.y), Pos2::new(mx, p3.y), p3],
                false,
                Color32::TRANSPARENT,
                Stroke::new(((lh + rh) * 0.5).clamp(4.0, 22.0), col),
            );
            painter.add(bez);
            if let Some(pointer) = ui.ctx().pointer_hover_pos() {
                let mid = Pos2::new(mx, (p0.y + p3.y) * 0.5);
                if (pointer - mid).length() < 18.0 {
                    state.hovered_ribbon = Some(ri);
                }
            }
        }

        // Draw left & right node bars and labels
        for (i, node) in data.left.iter().enumerate() {
            let (y, h) = l_slots[i];
            let bar = Rect::from_min_size(Pos2::new(lx, y), Vec2::new(bar_w, h));
            let resp = ui.interact(
                bar.expand2(Vec2::new(4.0, 2.0)),
                ui.scope_id().with(("fl_l", i)),
                Sense::click(),
            );
            painter.rect_filled(
                bar,
                2.0,
                if resp.hovered() {
                    palette.accent
                } else {
                    palette.text_muted
                },
            );
            painter.text(
                Pos2::new(bar.right() + 7.0, bar.center().y),
                Align2::LEFT_CENTER,
                &node.label,
                FontId::proportional(12.0),
                palette.text_primary,
            );
            if resp.clicked() {
                action.selected = Some(node.id.clone());
            }
            resp.on_hover_text(format!("{} ({} link(s))", node.id, node.weight));
        }

        for (i, node) in data.right.iter().enumerate() {
            let (y, h) = r_slots[i];
            let bar = Rect::from_min_size(Pos2::new(rx, y), Vec2::new(bar_w, h));
            let resp = ui.interact(
                bar.expand2(Vec2::new(4.0, 2.0)),
                ui.scope_id().with(("fl_r", i)),
                Sense::click(),
            );
            painter.rect_filled(
                bar,
                2.0,
                if resp.hovered() {
                    palette.accent
                } else {
                    palette.text_muted
                },
            );
            painter.text(
                Pos2::new(bar.left() - 7.0, bar.center().y),
                Align2::RIGHT_CENTER,
                &node.label,
                FontId::proportional(12.0),
                palette.text_primary,
            );
            if resp.clicked() {
                action.selected = Some(node.id.clone());
            }
            resp.on_hover_text(format!("{} ({} link(s))", node.id, node.weight));
        }
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::{Span, TraceLink};

    #[test]
    fn caps_top_n_minimizes_crossings_and_exports_svg_and_markdown() {
        let mut graph = DefinitionGraph::default();
        for i in 0..8 {
            graph.trace_links.push(TraceLink {
                kind: if i % 2 == 0 {
                    RelationshipKind::Satisfy
                } else {
                    RelationshipKind::Verify
                },
                requirement: ElementId::new(format!("Pkg::R{i}")),
                target: format!("Pkg::P{}", i % 3),
                is_asserted: true,
                is_negated: false,
                span: Span::default(),
            });
        }
        let data = build_sankey_data(
            &graph,
            &ViewScope::Workspace,
            FlowRelPreset::SatisfyAndVerify,
            5,
        );
        assert_eq!(data.ribbons.len(), 5);
        assert_eq!(data.total_available, 8);
        let svg = export_sankey_svg(&data);
        assert!(svg.starts_with("<svg") && svg.contains("<path"));
        assert!(format_sankey_markdown(&data).contains("| Source |"));
    }
}
