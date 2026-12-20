//! ISO 26262 Hazard Analysis & Risk Assessment (HARA) tabular workspace view.

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::fta_canvas::{show_fta_canvas, FtaCanvasState};
use crate::ui::theme::ThemePalette;
use egui::{Color32, ComboBox, RichText, ScrollArea, TextEdit, Ui};
use syssur_analysis::eval::SmtVerifyResponse;
use syssur_analysis::safety::{
    extract_hara_rows, format_hara_csv, format_hara_markdown, AsilLevel, Controllability, Exposure,
    Severity,
};
use syssur_analysis::safety_analysis::{
    format_fmea_csv, format_fmea_markdown, format_fta_mermaid, format_fta_open_psa_xml,
    format_fta_svg, generate_fmea, generate_fta, ActionPriority, DEFAULT_MISSION_HOURS,
};
use syssur_model::{DefinitionGraph, ElementId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SafetySubView {
    #[default]
    Hara,
    Fmea,
    Fta,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HaraAction {
    SelectElement(ElementId),
    TriggerSmtVerify,
    OpenVerificationTab,
}

#[derive(Clone, Debug)]
pub(crate) struct HaraViewState {
    pub(crate) sub_view: SafetySubView,
    pub(crate) search: String,
    pub(crate) asil_filter: Option<AsilLevel>,
    pub(crate) ap_filter: Option<ActionPriority>,
    pub(crate) fmea_sort_by_rpn: bool,
    pub(crate) fta_selected_tree: usize,
    pub(crate) fta_mission_hours: f64,
    pub(crate) fta_canvas: FtaCanvasState,
    pub(crate) status_msg: Option<String>,
    pub(crate) open_verification_requested: bool,
}

impl Default for HaraViewState {
    fn default() -> Self {
        Self {
            sub_view: SafetySubView::Hara,
            search: String::new(),
            asil_filter: None,
            ap_filter: None,
            fmea_sort_by_rpn: true,
            fta_selected_tree: 0,
            fta_mission_hours: DEFAULT_MISSION_HOURS,
            fta_canvas: FtaCanvasState::default(),
            status_msg: None,
            open_verification_requested: false,
        }
    }
}

fn asil_color32(lvl: AsilLevel) -> Color32 {
    let [r, g, b] = lvl.badge_rgb();
    Color32::from_rgb(r, g, b)
}

fn ap_color32(ap: ActionPriority, palette: &ThemePalette) -> Color32 {
    match ap {
        ActionPriority::High => palette.danger,
        ActionPriority::Medium => palette.warning,
        ActionPriority::Low => palette.success,
    }
}

pub(crate) fn show_hara_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut HaraViewState,
    solver_report: Option<&SmtVerifyResponse>,
    locale: Locale,
) -> Option<HaraAction> {
    let palette = ThemePalette::from_visuals(ui.visuals());

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr(locale, TextKey::TabHara)).strong());
        ui.separator();
        ui.selectable_value(&mut state.sub_view, SafetySubView::Hara, "HARA");
        ui.selectable_value(&mut state.sub_view, SafetySubView::Fmea, "FMEA / FMECA");
        ui.selectable_value(&mut state.sub_view, SafetySubView::Fta, "FTA");
    });
    ui.separator();

    match state.sub_view {
        SafetySubView::Hara => show_hara_subview(ui, graph, state, solver_report, &palette),
        SafetySubView::Fmea => show_fmea_subview(ui, graph, state, &palette),
        SafetySubView::Fta => show_fta_subview(ui, graph, state, &palette),
    }
}

fn show_hara_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut HaraViewState,
    solver_report: Option<&SmtVerifyResponse>,
    palette: &ThemePalette,
) -> Option<HaraAction> {
    let mut action: Option<HaraAction> = None;
    let all_rows = extract_hara_rows(graph);

    let (mut d_cnt, mut c_cnt, mut b_cnt, mut a_cnt, mut qm_cnt, mut mismatch_cnt) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for r in &all_rows {
        if r.has_asil_mismatch() {
            mismatch_cnt += 1;
        }
        match r.effective_asil() {
            Some(AsilLevel::D) => d_cnt += 1,
            Some(AsilLevel::C) => c_cnt += 1,
            Some(AsilLevel::B) => b_cnt += 1,
            Some(AsilLevel::A) => a_cnt += 1,
            Some(AsilLevel::Qm) => qm_cnt += 1,
            None => {}
        }
    }

    let q_lower = state.search.trim().to_ascii_lowercase();
    let filtered: Vec<_> = all_rows
        .iter()
        .filter(|r| {
            state
                .asil_filter
                .is_none_or(|f| r.effective_asil() == Some(f))
        })
        .filter(|r| {
            q_lower.is_empty()
                || r.event_name.to_ascii_lowercase().contains(&q_lower)
                || r.malfunction
                    .as_deref()
                    .is_some_and(|m| m.to_ascii_lowercase().contains(&q_lower))
                || r.situation
                    .as_deref()
                    .is_some_and(|s| s.to_ascii_lowercase().contains(&q_lower))
                || r.safety_goal_name
                    .as_deref()
                    .is_some_and(|g| g.to_ascii_lowercase().contains(&q_lower))
                || r.safe_state
                    .as_deref()
                    .is_some_and(|s| s.to_ascii_lowercase().contains(&q_lower))
        })
        .collect();

    ui.horizontal_wrapped(|ui| {
        for (lvl, cnt) in [
            (AsilLevel::D, d_cnt),
            (AsilLevel::C, c_cnt),
            (AsilLevel::B, b_cnt),
            (AsilLevel::A, a_cnt),
            (AsilLevel::Qm, qm_cnt),
        ] {
            let active = state.asil_filter == Some(lvl);
            let btn_lbl = RichText::new(format!("{}: {cnt}", lvl.short_label()))
                .small()
                .strong()
                .color(asil_color32(lvl));
            if ui.selectable_label(active, btn_lbl).clicked() {
                state.asil_filter = if active { None } else { Some(lvl) };
            }
        }
        if mismatch_cnt > 0 {
            ui.label(
                RichText::new(format!("⚠ Mismatches: {mismatch_cnt}"))
                    .small()
                    .strong()
                    .color(palette.danger),
            );
        }
    });

    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.search)
                .desired_width(220.0)
                .hint_text("Filter hazards, situations, safety goals..."),
        );
        if !state.search.is_empty() && ui.small_button("×").clicked() {
            state.search.clear();
        }
        if ui.button("Copy Markdown").clicked() {
            let md = format_hara_markdown(&all_rows);
            ui.ctx().copy_text(md);
            state.status_msg = Some(format!("Copied {} HARA row(s) as Markdown", all_rows.len()));
        }
        if ui.button("Copy CSV").clicked() {
            let csv = format_hara_csv(&all_rows);
            ui.ctx().copy_text(csv);
            state.status_msg = Some(format!("Copied {} HARA row(s) as CSV", all_rows.len()));
        }
        if ui
            .button("Verify ASIL (SMT)")
            .on_hover_text("Verify ISO 26262-9 ASIL decompositions algebraically (SMT) and architecturally (FFI)")
            .clicked()
        {
            action = Some(HaraAction::TriggerSmtVerify);
        }
        if let Some(rep) = solver_report {
            if !rep.asil_decompositions.is_empty() {
                let total = rep.asil_decompositions.len();
                let pass = rep
                    .asil_decompositions
                    .iter()
                    .filter(|d| d.overall_valid)
                    .count();
                let col = if pass == total {
                    palette.success
                } else {
                    palette.danger
                };
                if ui
                    .selectable_label(
                        false,
                        RichText::new(format!("ASIL SMT: {pass}/{total} valid"))
                            .small()
                            .strong()
                            .color(col),
                    )
                    .on_hover_text("Click to open Verification tab with full SMT + FFI decomposition proofs")
                    .clicked()
                {
                    action = Some(HaraAction::OpenVerificationTab);
                }
            }
        }
        if let Some(ref msg) = state.status_msg {
            ui.label(RichText::new(msg).small().color(palette.success));
        }
    });
    ui.separator();

    if all_rows.is_empty() {
        ui.add_space(16.0);
        ui.label(
            RichText::new("No ISO 26262 HazardousEvent elements found in the active workspace.")
                .color(palette.text_muted),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Import `AutomotiveSafety::ISO26262::*;` from Explorer → Libraries → Syssur Domain Libraries, or open File → Automotive AEB — ISO 26262 HARA.",
            )
            .small()
            .color(palette.text_muted),
        );
        return None;
    }

    ScrollArea::both().show(ui, |ui| {
        egui::Grid::new("iso26262_hara_table")
            .striped(true)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for hdr in [
                    "Hazardous Event",
                    "Malfunctioning Behavior",
                    "Operational Situation",
                    "S",
                    "E",
                    "C",
                    "ASIL",
                    "Safety Goal",
                    "FTTI",
                    "Safe State",
                    "FSR / TSR",
                ] {
                    ui.label(RichText::new(hdr).strong().small());
                }
                ui.end_row();

                for row in filtered {
                    let event_lbl = match &row.event_short_id {
                        Some(sid) => format!("[{sid}] {}", row.event_name),
                        None => row.event_name.clone(),
                    };
                    if ui
                        .selectable_label(false, RichText::new(&event_lbl).monospace().small())
                        .clicked()
                    {
                        action = Some(HaraAction::SelectElement(row.event_id.clone()));
                    }
                    ui.label(RichText::new(row.malfunction.as_deref().unwrap_or("—")).small());
                    ui.label(RichText::new(row.situation.as_deref().unwrap_or("—")).small());
                    ui.label(RichText::new(row.severity.map_or("—", Severity::label)).small());
                    ui.label(RichText::new(row.exposure.map_or("—", Exposure::label)).small());
                    ui.label(
                        RichText::new(row.controllability.map_or("—", Controllability::label))
                            .small(),
                    );

                    match (row.computed_asil, row.declared_asil) {
                        (Some(comp), Some(decl)) if comp != decl => {
                            ui.label(
                                RichText::new(format!(
                                    "{} ≠ {}",
                                    comp.short_label(),
                                    decl.short_label()
                                ))
                                .small()
                                .strong()
                                .color(palette.danger),
                            );
                        }
                        (Some(lvl), _) | (None, Some(lvl)) => {
                            ui.label(
                                RichText::new(lvl.short_label())
                                    .small()
                                    .strong()
                                    .color(asil_color32(lvl)),
                            );
                        }
                        (None, None) => {
                            ui.label(RichText::new("—").small().color(palette.text_muted));
                        }
                    }

                    if let (Some(gid), Some(glbl)) = (&row.safety_goal_id, &row.safety_goal_name) {
                        if ui
                            .selectable_label(false, RichText::new(glbl).small())
                            .clicked()
                        {
                            action = Some(HaraAction::SelectElement(gid.clone()));
                        }
                    } else {
                        let missing_col =
                            if row.effective_asil().is_some_and(|l| l != AsilLevel::Qm) {
                                palette.warning
                            } else {
                                palette.text_muted
                            };
                        ui.label(RichText::new("—").small().color(missing_col));
                    }

                    ui.label(RichText::new(row.ftti.as_deref().unwrap_or("—")).small());
                    ui.label(RichText::new(row.safe_state.as_deref().unwrap_or("—")).small());

                    let mut reqs = Vec::new();
                    reqs.extend(row.derived_fsrs.iter().cloned());
                    reqs.extend(row.derived_tsrs.iter().cloned());
                    ui.label(
                        RichText::new(if reqs.is_empty() {
                            "—".to_string()
                        } else {
                            reqs.join(", ")
                        })
                        .small(),
                    );
                    ui.end_row();
                }
            });
    });

    action
}

fn show_fmea_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut HaraViewState,
    palette: &ThemePalette,
) -> Option<HaraAction> {
    let mut action: Option<HaraAction> = None;
    let report = generate_fmea(graph);

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Rows: {}", report.rows.len()))
                .small()
                .strong(),
        );
        ui.separator();
        for (ap, cnt) in [
            (ActionPriority::High, report.high_ap_count),
            (ActionPriority::Medium, report.medium_ap_count),
            (ActionPriority::Low, report.low_ap_count),
        ] {
            let active = state.ap_filter == Some(ap);
            let lbl = RichText::new(format!("AP {}: {cnt}", ap.label()))
                .small()
                .strong()
                .color(ap_color32(ap, palette));
            if ui.selectable_label(active, lbl).clicked() {
                state.ap_filter = if active { None } else { Some(ap) };
            }
        }
        if let Some(max_rpn) = report.max_rpn {
            ui.separator();
            ui.label(RichText::new(format!("Max RPN: {max_rpn}")).small());
        }
        if let Some(fit) = report.total_residual_fit {
            ui.label(RichText::new(format!("Σ Residual FIT: {fit:.2}")).small());
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.search)
                .desired_width(210.0)
                .hint_text("Filter component, action, failure mode..."),
        );
        if !state.search.is_empty() && ui.small_button("×").clicked() {
            state.search.clear();
        }
        ui.checkbox(&mut state.fmea_sort_by_rpn, "Sort by RPN");
        if ui.button("Copy CSV").clicked() {
            ui.ctx().copy_text(format_fmea_csv(&report));
            state.status_msg = Some(format!("Copied {} FMEA row(s) as CSV", report.rows.len()));
        }
        if ui.button("Copy Markdown").clicked() {
            ui.ctx().copy_text(format_fmea_markdown(&report));
            state.status_msg = Some(format!(
                "Copied {} FMEA row(s) as Markdown",
                report.rows.len()
            ));
        }
        if ui.button("Copy JSON").clicked() {
            let json = serde_json::to_string_pretty(&report).unwrap_or_default();
            ui.ctx().copy_text(json);
            state.status_msg = Some("Copied FMEA report as JSON".to_string());
        }
        if let Some(ref msg) = state.status_msg {
            ui.label(RichText::new(msg).small().color(palette.success));
        }
    });
    ui.separator();

    if report.rows.is_empty() {
        ui.add_space(12.0);
        ui.label(
            RichText::new(
                "No FMEA entries derived yet — add parts/actions with @Asil or @FailureMode.",
            )
            .color(palette.text_muted),
        );
        return None;
    }

    let q_lower = state.search.trim().to_ascii_lowercase();
    let mut visible: Vec<_> = report
        .rows
        .iter()
        .filter(|r| {
            state
                .ap_filter
                .is_none_or(|ap| r.action_priority == Some(ap))
        })
        .filter(|r| {
            q_lower.is_empty()
                || r.element_name.to_ascii_lowercase().contains(&q_lower)
                || r.function_or_action.to_ascii_lowercase().contains(&q_lower)
                || r.failure_mode.to_ascii_lowercase().contains(&q_lower)
                || r.cause
                    .as_deref()
                    .is_some_and(|c| c.to_ascii_lowercase().contains(&q_lower))
        })
        .collect();
    if state.fmea_sort_by_rpn {
        visible.sort_by(|a, b| {
            b.rpn
                .unwrap_or(0)
                .cmp(&a.rpn.unwrap_or(0))
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    ScrollArea::both().show(ui, |ui| {
        egui::Grid::new("iso26262_fmea_grid")
            .striped(true)
            .spacing([10.0, 5.0])
            .show(ui, |ui| {
                for hdr in [
                    "ID",
                    "Element",
                    "Function / Action",
                    "ASIL",
                    "Failure Mode",
                    "Cause",
                    "Local / System Effect",
                    "Detection",
                    "S",
                    "O",
                    "D",
                    "RPN",
                    "AP",
                    "Res. FIT (DC)",
                ] {
                    ui.label(RichText::new(hdr).strong().small());
                }
                ui.end_row();

                for r in visible {
                    ui.label(RichText::new(&r.id).monospace().small());
                    if ui
                        .selectable_label(false, RichText::new(&r.element_name).small().strong())
                        .on_hover_text(&r.instance_path)
                        .clicked()
                    {
                        action = Some(HaraAction::SelectElement(r.element_id.clone()));
                    }
                    ui.label(RichText::new(&r.function_or_action).small());
                    if let Some(a) = r.asil {
                        ui.label(
                            RichText::new(a.short_label())
                                .small()
                                .strong()
                                .color(asil_color32(a)),
                        );
                    } else {
                        ui.label(RichText::new("—").small().color(palette.text_muted));
                    }

                    let fm_txt = if r.inferred {
                        format!("{} [inferred]", r.failure_mode)
                    } else {
                        r.failure_mode.clone()
                    };
                    ui.label(RichText::new(fm_txt).small());
                    ui.label(RichText::new(r.cause.as_deref().unwrap_or("—")).small());
                    let eff = match (&r.local_effect, &r.system_effect) {
                        (Some(l), Some(s)) => format!("{l} → {s}"),
                        (Some(l), None) => l.clone(),
                        (None, Some(s)) => s.clone(),
                        (None, None) => "—".to_string(),
                    };
                    ui.label(RichText::new(eff).small());
                    ui.label(
                        RichText::new(r.detection_mechanism.as_deref().unwrap_or("—")).small(),
                    );
                    ui.label(
                        RichText::new(r.severity.map_or("—".into(), |v| v.to_string())).small(),
                    );
                    ui.label(
                        RichText::new(r.occurrence.map_or("—".into(), |v| v.to_string())).small(),
                    );
                    ui.label(
                        RichText::new(r.detection.map_or("—".into(), |v| v.to_string())).small(),
                    );
                    ui.label(
                        RichText::new(r.rpn.map_or("—".into(), |v| v.to_string()))
                            .small()
                            .strong(),
                    );
                    if let Some(ap) = r.action_priority {
                        ui.label(
                            RichText::new(ap.label())
                                .small()
                                .strong()
                                .color(ap_color32(ap, palette)),
                        );
                    } else {
                        ui.label(RichText::new("—").small().color(palette.text_muted));
                    }
                    let fit_txt = match (r.residual_fit, r.diagnostic_coverage) {
                        (Some(f), Some(dc)) => format!("{f:.2} ({:.0}%)", dc * 100.0),
                        (Some(f), None) => format!("{f:.2}"),
                        _ => "—".to_string(),
                    };
                    ui.label(RichText::new(fit_txt).monospace().small());
                    ui.end_row();
                }
            });
    });

    action
}

fn show_fta_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut HaraViewState,
    palette: &ThemePalette,
) -> Option<HaraAction> {
    let mut action: Option<HaraAction> = None;
    let report = generate_fta(graph, state.fta_mission_hours);

    if report.trees.is_empty() {
        ui.add_space(12.0);
        ui.label(
            RichText::new(
                "No Fault Tree Top Events derived — define HazardousEvents or system parts with safety metadata.",
            )
            .color(palette.text_muted),
        );
        return None;
    }

    if state.fta_selected_tree >= report.trees.len() {
        state.fta_selected_tree = 0;
    }
    let tree = &report.trees[state.fta_selected_tree];

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Top Event:").small());
        ComboBox::from_id_salt("fta_top_event_combo")
            .selected_text(&tree.top_event_name)
            .show_ui(ui, |ui| {
                for (i, t) in report.trees.iter().enumerate() {
                    ui.selectable_value(&mut state.fta_selected_tree, i, &t.top_event_name);
                }
            });

        if let Some(asil) = tree.target_asil {
            ui.label(
                RichText::new(asil.short_label())
                    .small()
                    .strong()
                    .color(asil_color32(asil)),
            );
        }
        let pmhf_txt = match (
            tree.computed_pmhf_fit,
            tree.pmhf_target_fit,
            tree.pmhf_meets_target,
        ) {
            (Some(c), Some(t), Some(true)) => (
                format!("PMHF: {c:.3} FIT (< {t:.0} FIT PASS)"),
                palette.success,
            ),
            (Some(c), Some(t), Some(false)) => (
                format!("PMHF: {c:.3} FIT (> {t:.0} FIT FAIL)"),
                palette.danger,
            ),
            (Some(c), _, _) => (format!("PMHF: {c:.3} FIT"), palette.text_primary),
            _ => ("PMHF: qualitative only".to_string(), palette.text_muted),
        };
        ui.label(RichText::new(pmhf_txt.0).small().strong().color(pmhf_txt.1));
        ui.separator();
        ui.label(
            RichText::new(format!(
                "MCS: {} (SPF: {}, DPF: {})",
                tree.minimal_cut_sets.len(),
                tree.spf_count,
                tree.dpf_count
            ))
            .small(),
        );
    });

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Mission (h):").small());
        ui.add(
            egui::DragValue::new(&mut state.fta_mission_hours)
                .range(100.0..=200_000.0)
                .speed(100.0),
        );
        if ui.button("Copy SVG").clicked() {
            ui.ctx().copy_text(format_fta_svg(tree));
            state.status_msg = Some("Copied FTA diagram as SVG".to_string());
        }
        if ui.button("Copy Mermaid").clicked() {
            ui.ctx().copy_text(format_fta_mermaid(tree));
            state.status_msg = Some("Copied FTA diagram as Mermaid".to_string());
        }
        if ui.button("Copy Open-PSA XML").clicked() {
            ui.ctx().copy_text(format_fta_open_psa_xml(tree));
            state.status_msg = Some("Copied FTA as Open-PSA MEF XML".to_string());
        }
        if let Some(ref msg) = state.status_msg {
            ui.label(RichText::new(msg).small().color(palette.success));
        }
    });

    if let Some(clicked_id) = show_fta_canvas(ui, tree, &mut state.fta_canvas) {
        action = Some(HaraAction::SelectElement(clicked_id));
    }

    ui.add_space(4.0);
    ui.label(
        RichText::new(format!(
            "Minimal Cut Sets ({}) — ISO 26262 SPF / DPF Breakdown",
            tree.minimal_cut_sets.len()
        ))
        .strong()
        .small(),
    );
    ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
        egui::Grid::new("fta_mcs_grid")
            .striped(true)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.strong("Order");
                ui.strong("Classification");
                ui.strong("Cut Set Events");
                ui.strong("Probability");
                ui.strong("Equiv. FIT");
                ui.end_row();

                for m in &tree.minimal_cut_sets {
                    ui.label(RichText::new(m.order.to_string()).monospace().small());
                    let (cls, col) = if m.is_single_point_fault {
                        ("SPF (Single-Point)", palette.warning)
                    } else if m.order == 2 {
                        ("DPF (Dual-Point)", palette.success)
                    } else {
                        ("MPF (Multi-Point)", palette.text_muted)
                    };
                    ui.label(RichText::new(cls).small().color(col));
                    ui.label(RichText::new(m.events.join("  AND  ")).small());
                    ui.label(
                        RichText::new(
                            m.probability
                                .map_or("—".to_string(), |p| format!("{p:.3e}")),
                        )
                        .monospace()
                        .small(),
                    );
                    ui.label(
                        RichText::new(
                            m.equivalent_fit
                                .map_or("—".to_string(), |f| format!("{f:.4}")),
                        )
                        .monospace()
                        .small(),
                    );
                    ui.end_row();
                }
            });
    });

    action
}
