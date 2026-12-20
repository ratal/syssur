//! Standard `GridView` (`<grv>` — Chapter 9 §9.2.20):
//! Presents exposed model elements in a Tabular Element Grid, a Relationship Matrix,
//! and a Domain Library Trade-Study Comparison Table (`Analysis::TradeStudies`).

use super::{
    annotations_for_element, badges_for_element, filter_allows_element, generic_element_metaclass,
    view_filter_for_scope, ViewScope,
};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use syssur_lang::units::parse_quantity_to_si_hint;
use syssur_model::{DefinitionGraph, ElementId, RelationshipKind, TradeStudyNode, ViewFilter};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum GridSubMode {
    #[default]
    ElementTable,
    RelationshipMatrix,
    TradeStudy,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct GridViewState {
    pub(crate) mode: GridSubMode,
    pub(crate) search: String,
    pub(crate) kind_filter: String,
}

#[derive(Clone, Debug)]
pub(crate) struct GridRow {
    pub(crate) id: ElementId,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) stereotype: String,
    pub(crate) type_name: String,
    pub(crate) value_or_attrs: String,
    pub(crate) si_hint: String,
    pub(crate) doc: String,
}

fn scope_matches(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    id: &ElementId,
    metaclass: &str,
) -> bool {
    match scope {
        ViewScope::SysmlView(_) | ViewScope::Workspace => filter.is_none_or(|f| {
            f.matches_element(id) && filter_allows_element(graph, f, id, metaclass)
        }),
        ViewScope::AdHocRoot(root_id) => {
            if id == root_id {
                return true;
            }
            if id.as_str().starts_with(&format!("{}::", root_id.as_str())) {
                return true;
            }
            if let Some(pkg) = graph.packages.get(root_id) {
                if pkg.filtered_members.contains(id) {
                    return true;
                }
            }
            if let Some(pd) = graph.resolve_part_def(root_id) {
                if id == &pd.id || id.as_str().starts_with(&format!("{}::", pd.id.as_str())) {
                    return true;
                }
            }
            false
        }
    }
}

pub(crate) fn collect_grid_rows(graph: &DefinitionGraph, scope: &ViewScope) -> Vec<GridRow> {
    let filter = view_filter_for_scope(graph, scope);
    let mut rows = Vec::new();

    for pkg in graph.packages.values() {
        if scope_matches(graph, scope, filter.as_ref(), &pkg.id, "Package") {
            rows.push(GridRow {
                id: pkg.id.clone(),
                name: pkg.name.clone(),
                kind: "Package".to_string(),
                stereotype: pkg.stereotype().to_string(),
                type_name: String::new(),
                value_or_attrs: format!("{} imports", pkg.import_entries.len()),
                si_hint: String::new(),
                doc: String::new(),
            });
        }
    }

    for pd in graph.part_defs.values() {
        if scope_matches(graph, scope, filter.as_ref(), &pd.id, "PartDefinition") {
            let si_hints: Vec<String> = pd
                .attribute_usages
                .iter()
                .filter_map(|a| a.value_expr.as_deref().and_then(parse_quantity_to_si_hint))
                .collect();
            rows.push(GridRow {
                id: pd.id.clone(),
                name: pd.name.clone(),
                kind: "PartDef".to_string(),
                stereotype: "«part def»".to_string(),
                type_name: pd
                    .specializes
                    .iter()
                    .map(|s| s.short_name())
                    .collect::<Vec<_>>()
                    .join(", "),
                value_or_attrs: pd.attributes.join("; "),
                si_hint: si_hints.join("; "),
                doc: String::new(),
            });
        }
    }

    for pu in graph.top_level_parts.values() {
        if scope_matches(graph, scope, filter.as_ref(), &pu.id, "PartUsage") {
            let attrs: Vec<String> = pu.attributes.iter().map(|a| a.display_label()).collect();
            let si_hints: Vec<String> = pu
                .attributes
                .iter()
                .filter_map(|a| a.value_expr.as_deref().and_then(parse_quantity_to_si_hint))
                .collect();
            rows.push(GridRow {
                id: pu.id.clone(),
                name: pu.name.clone(),
                kind: "Part".to_string(),
                stereotype: "«part»".to_string(),
                type_name: pu
                    .type_def
                    .as_ref()
                    .map(|t| t.short_name().to_string())
                    .unwrap_or_default(),
                value_or_attrs: attrs.join("; "),
                si_hint: si_hints.join("; "),
                doc: String::new(),
            });
        }
    }

    for req in graph.requirements.values() {
        let req_mc = if req.is_usage {
            "RequirementUsage"
        } else {
            "RequirementDefinition"
        };
        if scope_matches(graph, scope, filter.as_ref(), &req.id, req_mc) {
            let attrs: Vec<String> = req.attributes.iter().map(|a| a.display_label()).collect();
            let si_hints: Vec<String> = req
                .attributes
                .iter()
                .filter_map(|a| a.value_expr.as_deref().and_then(parse_quantity_to_si_hint))
                .collect();
            rows.push(GridRow {
                id: req.id.clone(),
                name: req.name.clone(),
                kind: if req.is_usage {
                    "Requirement"
                } else {
                    "RequirementDef"
                }
                .to_string(),
                stereotype: if req.is_usage {
                    "«requirement»"
                } else {
                    "«requirement def»"
                }
                .to_string(),
                type_name: req
                    .type_def
                    .as_ref()
                    .map(|t| t.short_name().to_string())
                    .unwrap_or_default(),
                value_or_attrs: attrs.join("; "),
                si_hint: si_hints.join("; "),
                doc: req.doc.clone().unwrap_or_default(),
            });
        }
    }

    for act in graph.actions.values() {
        let act_mc = if act.is_def {
            "ActionDefinition"
        } else {
            "ActionUsage"
        };
        if scope_matches(graph, scope, filter.as_ref(), &act.id, act_mc) {
            rows.push(GridRow {
                id: act.id.clone(),
                name: act.name.clone(),
                kind: if act.is_def { "ActionDef" } else { "Action" }.to_string(),
                stereotype: if act.is_def {
                    "«action def»"
                } else {
                    "«action»"
                }
                .to_string(),
                type_name: act
                    .type_def
                    .as_ref()
                    .map(|t| t.short_name().to_string())
                    .unwrap_or_default(),
                value_or_attrs: format!("{} subactions", act.children.len()),
                si_hint: String::new(),
                doc: act.doc.clone().unwrap_or_default(),
            });
        }
    }

    for st in graph.states.values() {
        let st_mc = if st.is_def {
            "StateDefinition"
        } else {
            "StateUsage"
        };
        if scope_matches(graph, scope, filter.as_ref(), &st.id, st_mc) {
            rows.push(GridRow {
                id: st.id.clone(),
                name: st.name.clone(),
                kind: if st.is_def { "StateDef" } else { "State" }.to_string(),
                stereotype: if st.is_def {
                    "«state def»"
                } else {
                    "«state»"
                }
                .to_string(),
                type_name: String::new(),
                value_or_attrs: format!("{} substates", st.children.len()),
                si_hint: String::new(),
                doc: st.doc.clone().unwrap_or_default(),
            });
        }
    }

    for elem in graph.generic_elements.values() {
        if scope_matches(
            graph,
            scope,
            filter.as_ref(),
            &elem.id,
            generic_element_metaclass(elem),
        ) {
            let val = graph
                .element_modifiers
                .get(&elem.id)
                .and_then(|m| m.value_expr.clone())
                .unwrap_or_else(|| {
                    let mut parts = elem.members.clone();
                    if let Some(ref res) = elem.result_expr {
                        parts.push(format!("= {res}"));
                    }
                    parts.join("; ")
                });
            let si = parse_quantity_to_si_hint(&val).unwrap_or_default();
            let stereotype = if let Some(kw) = &elem.custom_keyword {
                if elem.is_def {
                    format!("«#{kw} def»")
                } else {
                    format!("«#{kw}»")
                }
            } else {
                format!("{:?}", elem.kind)
            };
            rows.push(GridRow {
                id: elem.id.clone(),
                name: elem.name.clone(),
                kind: format!("{:?}", elem.kind),
                stereotype,
                type_name: elem
                    .type_ref
                    .as_ref()
                    .map(|t| t.short_name().to_string())
                    .unwrap_or_default(),
                value_or_attrs: val,
                si_hint: si,
                doc: elem.doc.clone().unwrap_or_default(),
            });
        }
    }

    rows
}

fn rel_cell_badge(kind: RelationshipKind) -> (&'static str, Color32) {
    match kind {
        RelationshipKind::Connection => ("C", Color32::from_rgb(135, 175, 240)),
        RelationshipKind::Interface => ("I", Color32::from_rgb(100, 210, 175)),
        RelationshipKind::Flow => ("F", Color32::from_rgb(80, 220, 240)),
        RelationshipKind::SuccessionFlow => ("SF", Color32::from_rgb(80, 220, 240)),
        RelationshipKind::Allocate => ("A", Color32::from_rgb(185, 145, 245)),
        RelationshipKind::Satisfy => ("S", Color32::from_rgb(235, 185, 80)),
        RelationshipKind::Verify => ("V", Color32::from_rgb(115, 225, 145)),
        RelationshipKind::Derivation => ("D", Color32::from_rgb(245, 175, 75)),
        RelationshipKind::Causation => ("*", Color32::from_rgb(240, 110, 110)),
        RelationshipKind::Refinement => ("R", Color32::from_rgb(90, 215, 200)),
        RelationshipKind::Specialization => (":>", Color32::from_rgb(220, 185, 110)),
        RelationshipKind::FeatureTyping => (":", Color32::from_rgb(220, 185, 110)),
        RelationshipKind::Dependency => ("Dep", Color32::from_rgb(165, 175, 190)),
        RelationshipKind::Import => ("Imp", Color32::from_rgb(140, 185, 225)),
        RelationshipKind::Expose => ("Exp", Color32::from_rgb(100, 195, 235)),
        _ => ("~", Color32::from_gray(180)),
    }
}

fn render_trade_study(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    studies: Vec<&TradeStudyNode>,
    selected_element: &mut Option<ElementId>,
) {
    if studies.is_empty() {
        ui.label(
            RichText::new("No TradeStudies::TradeStudy analyses found in scope.")
                .color(Color32::from_gray(165)),
        );
        return;
    }

    for ts in studies {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(false, RichText::new(&ts.name).strong())
                    .clicked()
                {
                    *selected_element = Some(ts.id.clone());
                }
                if let Some(ref obj) = ts.objective {
                    ui.label(
                        RichText::new(format!("objective: {obj}"))
                            .color(Color32::from_rgb(130, 210, 175)),
                    );
                }
                if let Some(ref sel) = ts.selected_alternative {
                    ui.label(
                        RichText::new(format!("return: {sel}"))
                            .color(Color32::from_rgb(235, 195, 95)),
                    );
                }
            });

            let mut all_keys: Vec<String> = ts
                .alternatives
                .iter()
                .flat_map(|a| a.attributes.keys().cloned())
                .collect();
            all_keys.sort();
            all_keys.dedup();

            egui::Grid::new(("trade_study", &ts.id.0))
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("Alternative");
                    for k in &all_keys {
                        ui.strong(k);
                    }
                    ui.strong("Risk / Rationale");
                    ui.end_row();

                    for alt in &ts.alternatives {
                        if ui.selectable_label(false, &alt.name).clicked() {
                            *selected_element = Some(alt.id.clone());
                        }
                        for k in &all_keys {
                            let v = alt.attributes.get(k).map(String::as_str).unwrap_or("-");
                            let cell_txt = if let Some(si) = parse_quantity_to_si_hint(v) {
                                format!("{v} ({si})")
                            } else {
                                v.to_string()
                            };
                            ui.label(cell_txt);
                        }
                        let anns = annotations_for_element(graph, &alt.id);
                        let ann_summary: Vec<String> = anns
                            .into_iter()
                            .map(|a| {
                                if let Some(text) = a.properties.get("text") {
                                    format!("@{}: {}", a.metaclass, text)
                                } else if !a.properties.is_empty() {
                                    let props = a
                                        .properties
                                        .iter()
                                        .map(|(pk, pv)| format!("{pk}={pv}"))
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    format!("@{} ({props})", a.metaclass)
                                } else {
                                    format!("@{}", a.metaclass)
                                }
                            })
                            .collect();
                        ui.label(if ann_summary.is_empty() {
                            "-".to_string()
                        } else {
                            ann_summary.join(" | ")
                        });
                        ui.end_row();
                    }
                });
        });
    }
}

pub(crate) fn show_grid_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut GridViewState,
) -> Option<ElementId> {
    let mut selected_element = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("GridView <grv>").strong());
        ui.separator();
        ui.selectable_value(&mut state.mode, GridSubMode::ElementTable, "Element Table");
        ui.selectable_value(
            &mut state.mode,
            GridSubMode::RelationshipMatrix,
            "Relationship Matrix",
        );
        ui.selectable_value(&mut state.mode, GridSubMode::TradeStudy, "Trade Studies");
        ui.separator();
        ui.add(
            TextEdit::singleline(&mut state.search)
                .desired_width(180.0)
                .hint_text("Filter rows..."),
        );
        if state.mode == GridSubMode::ElementTable {
            ui.add(
                TextEdit::singleline(&mut state.kind_filter)
                    .desired_width(110.0)
                    .hint_text("Kind filter..."),
            );
        }
    });
    ui.separator();

    let rows = collect_grid_rows(graph, scope);
    let q = state.search.trim().to_ascii_lowercase();
    let kf = state.kind_filter.trim().to_ascii_lowercase();

    let filtered: Vec<&GridRow> = rows
        .iter()
        .filter(|r| {
            let text_ok = q.is_empty()
                || r.name.to_ascii_lowercase().contains(&q)
                || r.id.as_str().to_ascii_lowercase().contains(&q)
                || r.type_name.to_ascii_lowercase().contains(&q)
                || r.value_or_attrs.to_ascii_lowercase().contains(&q);
            let kind_ok = kf.is_empty() || r.kind.to_ascii_lowercase().contains(&kf);
            text_ok && kind_ok
        })
        .collect();

    ScrollArea::both().show(ui, |ui| match state.mode {
        GridSubMode::ElementTable => {
            egui::Grid::new("grid_view_element_table")
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("Name");
                    ui.strong("Kind");
                    ui.strong("Stereotype");
                    ui.strong("Type / Base");
                    ui.strong("Attributes / Value");
                    ui.strong("SI Equivalent");
                    ui.strong("Metadata");
                    ui.strong("Doc");
                    ui.end_row();

                    for r in filtered.iter().take(200) {
                        if ui.selectable_label(false, &r.name).clicked() {
                            selected_element = Some(r.id.clone());
                        }
                        ui.label(&r.kind);
                        ui.label(
                            RichText::new(&r.stereotype)
                                .small()
                                .color(Color32::from_rgb(165, 200, 230)),
                        );
                        ui.label(if r.type_name.is_empty() {
                            "-"
                        } else {
                            &r.type_name
                        });
                        ui.label(if r.value_or_attrs.is_empty() {
                            "-"
                        } else {
                            &r.value_or_attrs
                        });
                        ui.label(if r.si_hint.is_empty() {
                            "-"
                        } else {
                            &r.si_hint
                        });
                        let badges = badges_for_element(graph, &r.id);
                        let badge_txt = if badges.is_empty() {
                            "-".to_string()
                        } else {
                            badges
                                .iter()
                                .map(|(l, _)| l.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        ui.label(badge_txt);
                        let doc_short = if r.doc.chars().count() > 48 {
                            format!("{}...", r.doc.chars().take(45).collect::<String>())
                        } else if r.doc.is_empty() {
                            "-".to_string()
                        } else {
                            r.doc.clone()
                        };
                        ui.label(doc_short);
                        ui.end_row();
                    }
                });
        }
        GridSubMode::RelationshipMatrix => {
            let matrix_items: Vec<&GridRow> = filtered
                .iter()
                .copied()
                .filter(|r| r.kind != "Package")
                .take(22)
                .collect();
            if matrix_items.is_empty() {
                ui.label("No non-package elements in scope for Relationship Matrix.");
                return;
            }
            ui.label(
                RichText::new("Legend: C=Connect, I=Interface, F=Flow, A=Allocate, S=Satisfy, V=Verify, D=Derivation, *=Causation, R=Refinement, :>=Specializes")
                    .small()
                    .color(Color32::from_gray(175)),
            );
            egui::Grid::new("grid_view_rel_matrix")
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("From \\ To");
                    for col in &matrix_items {
                        ui.strong(col.name.chars().take(12).collect::<String>());
                    }
                    ui.end_row();

                    for row in &matrix_items {
                        if ui.selectable_label(false, &row.name).clicked() {
                            selected_element = Some(row.id.clone());
                        }
                        for col in &matrix_items {
                            if row.id == col.id {
                                ui.label(RichText::new("·").color(Color32::from_gray(90)));
                                continue;
                            }
                            let mut hits: Vec<RelationshipKind> = Vec::new();
                            for c in &graph.connections {
                                let s_leaf = c.source_path.rsplit('.').next().unwrap_or(&c.source_path);
                                let t_leaf = c.target_path.rsplit('.').next().unwrap_or(&c.target_path);
                                if (c.source_path == row.id.as_str()
                                    || s_leaf == row.name
                                    || c.source_path.ends_with(&format!("::{}", row.name)))
                                    && (c.target_path == col.id.as_str()
                                        || t_leaf == col.name
                                        || c.target_path.ends_with(&format!("::{}", col.name)))
                                {
                                    hits.push(c.kind);
                                }
                            }
                            for l in &graph.trace_links {
                                let t_leaf = l.target.rsplit('.').next().unwrap_or(&l.target);
                                if (l.target == row.id.as_str() || t_leaf == row.name)
                                    && (l.requirement == col.id || l.requirement.short_name() == col.name)
                                {
                                    hits.push(l.kind);
                                }
                            }
                            if let Some(pd) = graph.part_defs.get(&row.id) {
                                if pd.specializes.iter().any(|s| {
                                    s == &col.id || s.short_name() == col.name
                                }) {
                                    hits.push(RelationshipKind::Specialization);
                                }
                            }

                            if let Some(&first_kind) = hits.first() {
                                let (code, color) = rel_cell_badge(first_kind);
                                ui.label(RichText::new(code).strong().color(color))
                                    .on_hover_text(format!("{} -> {} ({hits:?})", row.name, col.name));
                            } else {
                                ui.label("");
                            }
                        }
                        ui.end_row();
                    }
                });
        }
        GridSubMode::TradeStudy => {
            let filter = view_filter_for_scope(graph, scope);
            let mut studies: Vec<&TradeStudyNode> = graph
                .trade_studies
                .values()
                .filter(|ts| scope_matches(graph, scope, filter.as_ref(), &ts.id, "AnalysisCaseUsage"))
                .collect();
            if studies.is_empty() {
                studies = graph.trade_studies.values().collect();
            }
            render_trade_study(ui, graph, studies, &mut selected_element);
        }
    });

    selected_element
}
