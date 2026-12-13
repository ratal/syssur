//! ISO 26262 Hazard Analysis & Risk Assessment (HARA) tabular workspace view.

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use syssur_lang::safety::{
    extract_hara_rows, format_hara_csv, format_hara_markdown, AsilLevel, Controllability, Exposure,
    Severity,
};
use syssur_model::{DefinitionGraph, ElementId};

#[derive(Clone, Debug, Default)]
pub(crate) struct HaraViewState {
    pub(crate) search: String,
    pub(crate) asil_filter: Option<AsilLevel>,
    pub(crate) status_msg: Option<String>,
}

fn asil_color32(lvl: AsilLevel) -> Color32 {
    let [r, g, b] = lvl.badge_rgb();
    Color32::from_rgb(r, g, b)
}

pub(crate) fn show_hara_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut HaraViewState,
    locale: Locale,
) -> Option<ElementId> {
    let palette = ThemePalette::from_visuals(ui.visuals());
    let mut selected: Option<ElementId> = None;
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
        ui.label(RichText::new(tr(locale, TextKey::TabHara)).strong());
        ui.separator();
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
        if let Some(ref msg) = state.status_msg {
            ui.label(RichText::new(msg).small().color(palette.success));
        }
    });
    ui.separator();

    if all_rows.is_empty() {
        ui.add_space(16.0);
        ui.label(
            RichText::new(
                "No ISO 26262 HazardousEvent elements found in the active workspace.",
            )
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
                        selected = Some(row.event_id.clone());
                    }
                    ui.label(
                        RichText::new(row.malfunction.as_deref().unwrap_or("—")).small(),
                    );
                    ui.label(
                        RichText::new(row.situation.as_deref().unwrap_or("—")).small(),
                    );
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

                    if let (Some(gid), Some(glbl)) = (&row.safety_goal_id, &row.safety_goal_name)
                    {
                        if ui
                            .selectable_label(false, RichText::new(glbl).small())
                            .clicked()
                        {
                            selected = Some(gid.clone());
                        }
                    } else {
                        let missing_col = if row
                            .effective_asil()
                            .is_some_and(|l| l != AsilLevel::Qm)
                        {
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

    selected
}
