//! ISO/SAE 21434 Cybersecurity workspace tab: TARA Matrix, MITRE CWE Attack Paths,
//! and UNECE R155 Annex 5 / ISO 21434 compliance posture.

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::attack_canvas::{show_attack_canvas, AttackCanvasState};
use crate::ui::theme::ThemePalette;
use egui::{Color32, ComboBox, RichText, ScrollArea, TextEdit, Ui};
use syssur_analysis::cyber::{
    format_attack_tree_mermaid, format_attack_tree_svg, format_compliance_markdown,
    format_tara_csv, format_tara_markdown, generate_attack_paths, generate_compliance_report,
    generate_tara, FeasibilityLevel, StrideCategory,
};
use syssur_model::{DefinitionGraph, ElementId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TaraSubView {
    #[default]
    TaraMatrix,
    AttackPaths,
    Compliance,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TaraViewState {
    pub(crate) sub_view: TaraSubView,
    pub(crate) search: String,
    pub(crate) stride_filter: Option<StrideCategory>,
    pub(crate) min_risk_filter: Option<u8>,
    pub(crate) selected_attack_tree: usize,
    pub(crate) attack_canvas: AttackCanvasState,
    pub(crate) status_msg: Option<String>,
}

fn risk_color32(risk: u8, palette: &ThemePalette) -> Color32 {
    match risk {
        5 | 4 => palette.danger,
        3 => palette.warning,
        _ => palette.success,
    }
}

fn feas_color32(f: FeasibilityLevel) -> Color32 {
    let [r, g, b] = f.badge_rgb();
    Color32::from_rgb(r, g, b)
}

fn stride_color32(s: StrideCategory) -> Color32 {
    let [r, g, b] = s.badge_rgb();
    Color32::from_rgb(r, g, b)
}

/// Renders the dedicated ISO 21434 Cybersecurity panel (`CenterTab::Tara`) and returns a selected `ElementId` if clicked.
pub(crate) fn show_tara_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TaraViewState,
    locale: Locale,
) -> Option<ElementId> {
    let palette = ThemePalette::from_visuals(ui.visuals());

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr(locale, TextKey::TabTara)).strong());
        ui.separator();
        ui.selectable_value(&mut state.sub_view, TaraSubView::TaraMatrix, "TARA Matrix");
        ui.selectable_value(
            &mut state.sub_view,
            TaraSubView::AttackPaths,
            "Attack Paths (CWE)",
        );
        ui.selectable_value(
            &mut state.sub_view,
            TaraSubView::Compliance,
            "UNECE R155 / ISO 21434",
        );
    });
    ui.separator();

    match state.sub_view {
        TaraSubView::TaraMatrix => show_tara_matrix_subview(ui, graph, state, &palette),
        TaraSubView::AttackPaths => show_attack_paths_subview(ui, graph, state, &palette),
        TaraSubView::Compliance => show_compliance_subview(ui, graph, state, &palette),
    }
}

fn show_tara_matrix_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TaraViewState,
    palette: &ThemePalette,
) -> Option<ElementId> {
    let mut selected: Option<ElementId> = None;
    let report = generate_tara(graph);

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "Assets: {} | Threats: {}",
                report.assets.len(),
                report.threats.len()
            ))
            .small()
            .strong(),
        );
        ui.separator();
        ui.label(
            RichText::new(format!("High/Crit (>=4): {}", report.critical_high_count))
                .small()
                .color(if report.critical_high_count > 0 {
                    palette.warning
                } else {
                    palette.success
                }),
        );
        ui.label(
            RichText::new(format!(
                "Unmitigated High: {}",
                report.unmitigated_high_count
            ))
            .small()
            .strong()
            .color(if report.unmitigated_high_count > 0 {
                palette.danger
            } else {
                palette.success
            }),
        );
        ui.label(RichText::new(format!("Safety-linked: {}", report.safety_linked_count)).small());
        ui.separator();
        for s in [
            StrideCategory::Spoofing,
            StrideCategory::Tampering,
            StrideCategory::Repudiation,
            StrideCategory::InformationDisclosure,
            StrideCategory::DenialOfService,
            StrideCategory::ElevationOfPrivilege,
        ] {
            let active = state.stride_filter == Some(s);
            let lbl = RichText::new(s.short_code())
                .small()
                .strong()
                .color(stride_color32(s));
            if ui
                .selectable_label(active, lbl)
                .on_hover_text(s.label())
                .clicked()
            {
                state.stride_filter = if active { None } else { Some(s) };
            }
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.search)
                .desired_width(210.0)
                .hint_text("Filter asset, threat, CWE, control..."),
        );
        if !state.search.is_empty() && ui.small_button("×").clicked() {
            state.search.clear();
        }
        let high_only = state.min_risk_filter == Some(4);
        if ui.selectable_label(high_only, "Risk >= 4").clicked() {
            state.min_risk_filter = if high_only { None } else { Some(4) };
        }
        if ui.button("Copy CSV").clicked() {
            ui.ctx().copy_text(format_tara_csv(&report));
            state.status_msg = Some(format!(
                "Copied {} TARA row(s) as CSV",
                report.threats.len()
            ));
        }
        if ui.button("Copy Markdown").clicked() {
            ui.ctx().copy_text(format_tara_markdown(&report));
            state.status_msg = Some("Copied TARA matrix as Markdown".to_string());
        }
        if ui.button("Copy JSON").clicked() {
            let json = serde_json::to_string_pretty(&report).unwrap_or_default();
            ui.ctx().copy_text(json);
            state.status_msg = Some("Copied TARA report as JSON".to_string());
        }
        if let Some(ref msg) = state.status_msg {
            ui.label(RichText::new(msg).small().color(palette.success));
        }
    });
    ui.separator();

    if report.threats.is_empty() {
        ui.add_space(12.0);
        ui.label(
            RichText::new(
                "No ISO/SAE 21434 threats or assets found — import `AutomotiveCybersecurity::ISO21434::*;` or open File → Connected Vehicle — ISO 21434 TARA.",
            )
            .color(palette.text_muted),
        );
        return None;
    }

    let q_lower = state.search.trim().to_ascii_lowercase();
    let visible: Vec<_> = report
        .threats
        .iter()
        .filter(|t| state.stride_filter.is_none_or(|s| t.stride == s))
        .filter(|t| state.min_risk_filter.is_none_or(|mr| t.risk_value >= mr))
        .filter(|t| {
            q_lower.is_empty()
                || t.name.to_ascii_lowercase().contains(&q_lower)
                || t.target_asset.to_ascii_lowercase().contains(&q_lower)
                || t.cwe_id
                    .as_deref()
                    .is_some_and(|c| c.to_ascii_lowercase().contains(&q_lower))
                || t.controls
                    .iter()
                    .any(|c| c.to_ascii_lowercase().contains(&q_lower))
        })
        .collect();

    ScrollArea::both().show(ui, |ui| {
        egui::Grid::new("iso21434_tara_grid")
            .striped(true)
            .spacing([10.0, 5.0])
            .show(ui, |ui| {
                for hdr in [
                    "ID",
                    "Threat Scenario",
                    "Asset",
                    "STRIDE",
                    "R155",
                    "MITRE CWE",
                    "S/F/O/P",
                    "AP / Feas.",
                    "Risk (Res.)",
                    "CAL",
                    "Treatment",
                    "Controls / Safety Link",
                ] {
                    ui.label(RichText::new(hdr).strong().small());
                }
                ui.end_row();

                for t in visible {
                    ui.label(RichText::new(&t.id).monospace().small());
                    if ui
                        .selectable_label(false, RichText::new(&t.name).small().strong())
                        .clicked()
                    {
                        selected = Some(t.element_id.clone());
                    }
                    ui.label(RichText::new(&t.target_asset).small());
                    ui.label(
                        RichText::new(t.stride.label())
                            .small()
                            .strong()
                            .color(stride_color32(t.stride)),
                    );
                    ui.label(
                        RichText::new(t.unece_r155.map_or("—", |u| u.code()))
                            .monospace()
                            .small(),
                    );
                    ui.label(
                        RichText::new(t.cwe_id.as_deref().unwrap_or("—"))
                            .monospace()
                            .small(),
                    );
                    ui.label(RichText::new(t.impact.compact_label()).monospace().small());

                    let feas_txt = match t.attack_potential {
                        Some(ap) => format!("{ap} ({})", t.feasibility.label()),
                        None => t.feasibility.label().to_string(),
                    };
                    ui.label(
                        RichText::new(feas_txt)
                            .small()
                            .color(feas_color32(t.feasibility)),
                    );

                    let risk_txt = if t.residual_risk != t.risk_value {
                        format!("{}/5 ({}/5)", t.risk_value, t.residual_risk)
                    } else {
                        format!("{}/5", t.risk_value)
                    };
                    ui.label(
                        RichText::new(risk_txt)
                            .small()
                            .strong()
                            .color(risk_color32(t.residual_risk, palette)),
                    );
                    ui.label(RichText::new(t.cal.label()).small().strong());
                    ui.label(RichText::new(t.treatment.map_or("—", |tr| tr.label())).small());
                    let mut notes = t.controls.clone();
                    if let Some(a) = t.safety_asil {
                        notes.push(format!("ISO26262 {}", a.short_label()));
                    }
                    ui.label(
                        RichText::new(if notes.is_empty() {
                            "—".to_string()
                        } else {
                            notes.join(" · ")
                        })
                        .small(),
                    );
                    ui.end_row();
                }
            });
    });

    selected
}

fn show_attack_paths_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TaraViewState,
    palette: &ThemePalette,
) -> Option<ElementId> {
    let mut selected: Option<ElementId> = None;
    let rep = generate_attack_paths(graph);

    if rep.trees.is_empty() && rep.multi_hop_paths.is_empty() {
        ui.add_space(12.0);
        ui.label(
            RichText::new("No attack paths or CWE vectors extracted from the workspace.")
                .color(palette.text_muted),
        );
        return None;
    }

    if !rep.trees.is_empty() {
        if state.selected_attack_tree >= rep.trees.len() {
            state.selected_attack_tree = 0;
        }
        let tree = &rep.trees[state.selected_attack_tree];

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Attack Tree:").small());
            ComboBox::from_id_salt("cyber_attack_tree_combo")
                .selected_text(&tree.title)
                .show_ui(ui, |ui| {
                    for (i, t) in rep.trees.iter().enumerate() {
                        ui.selectable_value(&mut state.selected_attack_tree, i, &t.title);
                    }
                });

            ui.label(
                RichText::new(format!("Feasibility: {}", tree.overall_feasibility.label()))
                    .small()
                    .strong()
                    .color(feas_color32(tree.overall_feasibility)),
            );
            if let Some(ap) = tree.best_attack_potential {
                ui.label(RichText::new(format!("Min AP: {ap}")).small());
            }
            ui.label(
                RichText::new(format!(
                    "Steps: {} (unmitigated: {})",
                    tree.step_count, tree.unmitigated_steps
                ))
                .small(),
            );
            if ui.button("Copy SVG").clicked() {
                ui.ctx().copy_text(format_attack_tree_svg(tree));
                state.status_msg = Some("Copied Attack Tree SVG".to_string());
            }
            if ui.button("Copy Mermaid").clicked() {
                ui.ctx().copy_text(format_attack_tree_mermaid(tree));
                state.status_msg = Some("Copied Attack Tree Mermaid".to_string());
            }
        });

        if let Some(clicked_id) = show_attack_canvas(ui, tree, &mut state.attack_canvas) {
            selected = Some(clicked_id);
        }
    }

    if !rep.multi_hop_paths.is_empty() {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "Discovered Multi-Hop Attack Paths ({})",
                rep.multi_hop_paths.len()
            ))
            .strong()
            .small(),
        );
        ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
            egui::Grid::new("cyber_multihop_grid")
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.strong("Path");
                    ui.strong("Entry -> Target");
                    ui.strong("Chain");
                    ui.strong("CWE Hints");
                    ui.strong("Feas.");
                    ui.strong("Mitigations");
                    ui.end_row();
                    for p in &rep.multi_hop_paths {
                        ui.label(RichText::new(&p.id).monospace().small());
                        ui.label(
                            RichText::new(format!("{} -> {}", p.entry_asset, p.target_asset))
                                .small(),
                        );
                        ui.label(RichText::new(p.hops.join(" -> ")).small());
                        ui.label(
                            RichText::new(if p.cwe_hints.is_empty() {
                                "—".to_string()
                            } else {
                                p.cwe_hints.join(", ")
                            })
                            .monospace()
                            .small(),
                        );
                        ui.label(
                            RichText::new(p.estimated_feasibility.label())
                                .small()
                                .color(feas_color32(p.estimated_feasibility)),
                        );
                        ui.label(
                            RichText::new(if p.mitigated_by.is_empty() {
                                "—".to_string()
                            } else {
                                p.mitigated_by.join(", ")
                            })
                            .small(),
                        );
                        ui.end_row();
                    }
                });
        });
    }

    selected
}

fn show_compliance_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TaraViewState,
    palette: &ThemePalette,
) -> Option<ElementId> {
    let mut selected: Option<ElementId> = None;
    let rep = generate_compliance_report(graph);

    ui.horizontal_wrapped(|ui| {
        let score_col = if rep.compliance_pct >= 70 && rep.findings.is_empty() {
            palette.success
        } else if rep.findings.iter().any(|f| f.severity == "Error") {
            palette.danger
        } else {
            palette.warning
        };
        ui.label(
            RichText::new(format!(
                "ISO 21434 Compliance Score: {}% | UNECE R155: {}/7 addressed ({} mitigated) | Findings: {}",
                rep.compliance_pct,
                rep.categories_addressed,
                rep.categories_mitigated,
                rep.findings.len()
            ))
            .small()
            .strong()
            .color(score_col),
        );
        if ui.button("Copy Markdown").clicked() {
            ui.ctx().copy_text(format_compliance_markdown(&rep));
            state.status_msg = Some("Copied ISO 21434 / UNECE R155 report".to_string());
        }
        if ui.button("Copy JSON").clicked() {
            let json = serde_json::to_string_pretty(&rep).unwrap_or_default();
            ui.ctx().copy_text(json);
            state.status_msg = Some("Copied compliance report as JSON".to_string());
        }
        if let Some(ref msg) = state.status_msg {
            ui.label(RichText::new(msg).small().color(palette.success));
        }
    });
    ui.separator();

    ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("UNECE R155 Annex 5 Coverage (4.3.1 .. 4.3.7)").strong());
        egui::Grid::new("unece_r155_grid")
            .striped(true)
            .spacing([12.0, 5.0])
            .show(ui, |ui| {
                ui.strong("Code");
                ui.strong("UNECE R155 Annex 5 Threat Category");
                ui.strong("Threats");
                ui.strong("Mitigated");
                ui.strong("Max Risk");
                ui.strong("Status");
                ui.end_row();
                for c in &rep.unece_coverage {
                    ui.label(RichText::new(&c.code).monospace().small().strong());
                    ui.label(RichText::new(&c.title).small());
                    ui.label(RichText::new(c.threat_count.to_string()).small());
                    ui.label(RichText::new(c.mitigated_count.to_string()).small());
                    ui.label(
                        RichText::new(if c.max_risk == 0 {
                            "—".to_string()
                        } else {
                            format!("{}/5", c.max_risk)
                        })
                        .small(),
                    );
                    let st_col = match c.status.as_str() {
                        "Mitigated" => palette.success,
                        "Exposed" => palette.danger,
                        _ => palette.text_muted,
                    };
                    ui.label(RichText::new(&c.status).small().strong().color(st_col));
                    ui.end_row();
                }
            });

        ui.add_space(10.0);
        ui.label(
            RichText::new(format!(
                "ISO/SAE 21434 Normative Findings ({})",
                rep.findings.len()
            ))
            .strong(),
        );
        if rep.findings.is_empty() {
            ui.label(
                RichText::new("No ISO 21434 normative lint violations detected.")
                    .small()
                    .color(palette.success),
            );
        } else {
            for f in &rep.findings {
                let col = if f.severity == "Error" {
                    palette.danger
                } else {
                    palette.warning
                };
                if ui
                    .selectable_label(
                        false,
                        RichText::new(format!("[{}] `{}` — {}", f.severity, f.rule, f.message))
                            .small()
                            .color(col),
                    )
                    .clicked()
                {
                    if let Some(ref eid) = f.element_id {
                        selected = Some(eid.clone());
                    }
                }
            }
        }
    });

    selected
}
