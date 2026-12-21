//! Standard `GridView` (`<grv>` — Chapter 9 §9.2.20):
//! Focused, filterable tabular element inventory with CSV and Markdown export.
//! (Relationship matrix navigation lives in `HeatmapView` and Trade Studies live in
//! the dedicated Activity Rail workbench.)

use super::{
    badges_for_element, filter_allows_element, generic_element_metaclass, view_filter_for_scope,
    ViewScope,
};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use syssur_lang::units::parse_quantity_to_si_hint;
use syssur_model::{DefinitionGraph, ElementId, ViewFilter};

#[derive(Clone, Debug, Default)]
pub(crate) struct GridViewState {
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

#[derive(Clone, Debug, Default)]
pub(crate) struct GridViewAction {
    pub(crate) selected: Option<ElementId>,
    pub(crate) status_msg: Option<String>,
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
            if id == root_id || id.as_str().starts_with(&format!("{}::", root_id.as_str())) {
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
        if pkg.is_library && pkg.is_standard {
            continue;
        }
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
                doc: pd.doc.clone().unwrap_or_default(),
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

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub(crate) fn format_grid_csv(rows: &[&GridRow]) -> String {
    let mut out = String::from("QualifiedId,Name,Kind,Stereotype,Type,AttributesOrValue,SI,Doc\n");
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv_escape(r.id.as_str()),
            csv_escape(&r.name),
            csv_escape(&r.kind),
            csv_escape(&r.stereotype),
            csv_escape(&r.type_name),
            csv_escape(&r.value_or_attrs),
            csv_escape(&r.si_hint),
            csv_escape(&r.doc.replace('\n', " ")),
        ));
    }
    out
}

pub(crate) fn format_grid_markdown(rows: &[&GridRow]) -> String {
    let mut out = String::from(
        "| Name | Kind | Stereotype | Type | Attributes / Value | SI |\n|---|---|---|---|---|---|\n",
    );
    for r in rows {
        let attrs_clean = if r.value_or_attrs.is_empty() {
            "-".to_string()
        } else {
            r.value_or_attrs.replace('|', "/")
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            r.name,
            r.kind,
            r.stereotype,
            if r.type_name.is_empty() {
                "-"
            } else {
                &r.type_name
            },
            attrs_clean,
            if r.si_hint.is_empty() {
                "-"
            } else {
                &r.si_hint
            },
        ));
    }
    out
}

pub(crate) fn show_grid_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut GridViewState,
) -> GridViewAction {
    let mut action = GridViewAction::default();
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

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("GridView <grv>").strong());
        ui.label(
            RichText::new(format!("{} / {}", filtered.len(), rows.len()))
                .small()
                .weak(),
        );
        ui.separator();
        ui.add(
            TextEdit::singleline(&mut state.search)
                .desired_width(180.0)
                .hint_text("Filter rows..."),
        );
        ui.add(
            TextEdit::singleline(&mut state.kind_filter)
                .desired_width(110.0)
                .hint_text("Kind filter..."),
        );
        ui.separator();
        if ui.button("Export CSV").clicked() {
            let csv = format_grid_csv(&filtered);
            action.status_msg = Some(crate::io::export_text_ext("grid_elements.csv", "csv", &csv));
        }
        if ui.button("Export MD").clicked() {
            let md = format_grid_markdown(&filtered);
            action.status_msg = Some(crate::io::export_text_ext("grid_elements.md", "md", &md));
        }
    });
    ui.separator();

    let badge_color = if ui.visuals().dark_mode {
        Color32::from_rgb(165, 200, 230)
    } else {
        Color32::from_rgb(3, 105, 161)
    };

    ScrollArea::both().show(ui, |ui| {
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

                for r in filtered.iter().take(400) {
                    if ui.selectable_label(false, &r.name).clicked() {
                        action.selected = Some(r.id.clone());
                    }
                    ui.label(&r.kind);
                    ui.label(RichText::new(&r.stereotype).small().color(badge_color));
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
    });

    action
}
