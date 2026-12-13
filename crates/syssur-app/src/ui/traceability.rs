//! Enriched Traceability Matrix & Suspect Links review/acknowledgement workflow panel.

use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{Button, Color32, RichText, ScrollArea, TextEdit, Ui};
use std::collections::BTreeSet;
use syssur_lang::suspect::{
    analyze_suspect_links, format_suspect_csv, format_suspect_markdown, SuspectLinkItem,
    SuspectLinkKind, SuspectReport, SuspectStatus,
};
use syssur_model::{DefinitionGraph, ElementId, RelationshipKind, VerificationStatus};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TraceabilitySubView {
    #[default]
    Matrix,
    SuspectLinks,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TraceabilityAction {
    SelectElement(ElementId),
    InitializeBaseline,
    AcknowledgeLinks {
        link_ids: Vec<String>,
        reviewer: String,
        rationale: String,
    },
    ReflagLinks {
        link_ids: Vec<String>,
    },
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TraceabilityViewState {
    pub(crate) sub_view: TraceabilitySubView,
    pub(crate) search: String,
    pub(crate) status_filter: Option<SuspectStatus>,
    pub(crate) kind_filter: Option<SuspectLinkKind>,
    pub(crate) selected_links: BTreeSet<String>,
    pub(crate) expanded_diff_link: Option<String>,
    pub(crate) reviewer_input: String,
    pub(crate) rationale_input: String,
    pub(crate) status_msg: Option<String>,
}

fn status_color(status: SuspectStatus, palette: &ThemePalette) -> Color32 {
    match status {
        SuspectStatus::DirectSuspect => palette.danger,
        SuspectStatus::TransitiveSuspect => palette.warning,
        SuspectStatus::Unbaselined => palette.text_muted,
        SuspectStatus::Clean => palette.success,
    }
}

/// Renders the enriched `CenterTab::Traceability` view (`Matrix` + `Suspect Links`).
pub(crate) fn show_traceability_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TraceabilityViewState,
    default_reviewer: &str,
    locale: Locale,
) -> Option<TraceabilityAction> {
    if state.reviewer_input.trim().is_empty() && !default_reviewer.trim().is_empty() {
        state.reviewer_input = default_reviewer.to_string();
    }
    let palette = ThemePalette::from_visuals(ui.visuals());
    let report = analyze_suspect_links(graph);
    let suspect_cnt = report.total_suspect_count();

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut state.sub_view,
            TraceabilitySubView::Matrix,
            tr(locale, TextKey::TraceSubMatrix),
        );
        let sus_label = if suspect_cnt > 0 {
            format!("{} ({suspect_cnt})", tr(locale, TextKey::TraceSubSuspectLinks))
        } else {
            tr(locale, TextKey::TraceSubSuspectLinks).to_string()
        };
        let sus_text = if suspect_cnt > 0 {
            RichText::new(sus_label).strong().color(palette.warning)
        } else {
            RichText::new(sus_label)
        };
        if ui
            .selectable_label(state.sub_view == TraceabilitySubView::SuspectLinks, sus_text)
            .clicked()
        {
            state.sub_view = TraceabilitySubView::SuspectLinks;
        }
        if let Some(ref msg) = state.status_msg {
            ui.separator();
            ui.label(RichText::new(msg).small().color(palette.text_muted));
        }
    });
    ui.separator();

    match state.sub_view {
        TraceabilitySubView::Matrix => show_matrix_subview(ui, graph, &report, locale, &palette),
        TraceabilitySubView::SuspectLinks => {
            show_suspect_subview(ui, &report, state, locale, &palette)
        }
    }
}

fn show_matrix_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    report: &SuspectReport,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TraceabilityAction> {
    let mut action: Option<TraceabilityAction> = None;
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.label(
            RichText::new("Requirements, Satisfy / Verify / Refine / Derive Links, and Verdicts")
                .strong(),
        );
        let linked: BTreeSet<&str> = graph
            .trace_links
            .iter()
            .filter(|l| {
                l.kind == RelationshipKind::Satisfy || l.kind == RelationshipKind::Verify
            })
            .map(|l| l.requirement.short_name())
            .collect();

        egui::Grid::new("trace_grid").striped(true).show(ui, |ui| {
            ui.strong(tr(locale, TextKey::VerifyColId));
            ui.strong(tr(locale, TextKey::VerifyColRequirement));
            ui.strong(tr(locale, TextKey::VerifyColLink));
            ui.strong(tr(locale, TextKey::VerifyColLinkedElements));
            ui.strong("Suspect");
            ui.strong(tr(locale, TextKey::VerifyColConstraintVerdict));
            ui.end_row();

            for req in graph.requirements.values() {
                ui.label(req.short_id.as_deref().unwrap_or("-"));
                if ui.selectable_label(false, &req.name).clicked() {
                    action = Some(TraceabilityAction::SelectElement(req.id.clone()));
                }
                let has_conn = report
                    .links
                    .iter()
                    .any(|l| l.upstream_id == req.id || l.downstream_id == req.id);
                let is_linked = linked.contains(req.name.as_str()) || has_conn;
                ui.label(if is_linked {
                    tr(locale, TextKey::VerifyCovLinked)
                } else {
                    tr(locale, TextKey::VerifyCovOpen)
                });

                let mut targets: Vec<String> = graph
                    .trace_links
                    .iter()
                    .filter(|l| l.requirement.short_name() == req.name)
                    .map(|l| format!("{:?}: {}", l.kind, l.target))
                    .collect();
                for l in &report.links {
                    if matches!(l.kind, SuspectLinkKind::Derive | SuspectLinkKind::Refine)
                        && (l.upstream_id == req.id || l.downstream_id == req.id)
                    {
                        let txt = format!("{}: {} -> {}", l.kind.label(), l.upstream_name, l.downstream_name);
                        if !targets.contains(&txt) {
                            targets.push(txt);
                        }
                    }
                }
                ui.label(if targets.is_empty() {
                    "-".to_string()
                } else {
                    targets.join(", ")
                });

                let worst_status = report
                    .links
                    .iter()
                    .filter(|l| l.upstream_id == req.id || l.downstream_id == req.id)
                    .map(|l| l.status)
                    .max_by_key(|s| match s {
                        SuspectStatus::DirectSuspect => 3,
                        SuspectStatus::TransitiveSuspect => 2,
                        SuspectStatus::Unbaselined => 1,
                        SuspectStatus::Clean => 0,
                    });
                match worst_status {
                    Some(st) => {
                        ui.label(RichText::new(st.label()).color(status_color(st, palette)));
                    }
                    None => {
                        ui.label("-");
                    }
                }

                let req_verdict = graph.verdicts.iter().find(|v| {
                    v.context.as_deref().is_some_and(|ctx| {
                        let ctx_short = ctx.rsplit("::").next().unwrap_or(ctx);
                        ctx_short.eq_ignore_ascii_case(&req.name)
                    })
                });
                match req_verdict.map(|v| &v.status) {
                    Some(VerificationStatus::Satisfied) => {
                        ui.label(
                            RichText::new(tr(locale, TextKey::VerdictSatisfied))
                                .color(palette.success),
                        );
                    }
                    Some(VerificationStatus::Violated) => {
                        ui.label(
                            RichText::new(tr(locale, TextKey::VerdictViolated))
                                .color(palette.danger),
                        );
                    }
                    Some(VerificationStatus::Undecided(reason)) => {
                        let msg = tr_args(
                            locale,
                            "verdict-undecided",
                            &[("reason", FluentValue::from(reason.as_str()))],
                        );
                        ui.label(RichText::new(msg).color(palette.warning));
                    }
                    None => {
                        ui.label("-");
                    }
                }
                ui.end_row();
            }
        });

        if !graph.verdicts.is_empty() {
            ui.separator();
            ui.label(RichText::new(tr(locale, TextKey::TraceEvaluatedVerdicts)).strong());
            egui::Grid::new("verdict_grid").striped(true).show(ui, |ui| {
                ui.strong(tr(locale, TextKey::VerifyColContext));
                ui.strong(tr(locale, TextKey::VerifyColFile));
                ui.strong(tr(locale, TextKey::VerifyColVerdict));
                ui.end_row();

                for v in &graph.verdicts {
                    ui.label(v.context.as_deref().unwrap_or(&v.name));
                    ui.label(&v.span.file);
                    match &v.status {
                        VerificationStatus::Satisfied => {
                            ui.label(
                                RichText::new(tr(locale, TextKey::VerdictSatisfied))
                                    .color(palette.success),
                            );
                        }
                        VerificationStatus::Violated => {
                            ui.label(
                                RichText::new(tr(locale, TextKey::VerdictViolated))
                                    .color(palette.danger),
                            );
                        }
                        VerificationStatus::Undecided(r) => {
                            let msg = tr_args(
                                locale,
                                "verdict-undecided",
                                &[("reason", FluentValue::from(r.as_str()))],
                            );
                            ui.label(RichText::new(msg).color(palette.warning));
                        }
                    }
                    ui.end_row();
                }
            });
        }
    });
    action
}

fn show_suspect_subview(
    ui: &mut Ui,
    report: &SuspectReport,
    state: &mut TraceabilityViewState,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TraceabilityAction> {
    let mut action: Option<TraceabilityAction> = None;

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Direct Suspect: {}", report.direct_suspect_count))
                .strong()
                .color(if report.direct_suspect_count > 0 {
                    palette.danger
                } else {
                    palette.text_muted
                }),
        );
        ui.separator();
        ui.label(
            RichText::new(format!("Transitive: {}", report.transitive_suspect_count))
                .strong()
                .color(if report.transitive_suspect_count > 0 {
                    palette.warning
                } else {
                    palette.text_muted
                }),
        );
        ui.separator();
        ui.label(RichText::new(format!("Clean: {}", report.clean_count)).color(palette.success));
        ui.separator();
        ui.label(
            RichText::new(format!("Unbaselined: {}", report.unbaselined_count))
                .color(palette.text_muted),
        );
    });

    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr(locale, TextKey::TraceActionInitBaseline))
            .on_hover_text("Write or update @SuspectBaseline on all upstream elements (Ctrl+Z undoable)")
            .clicked()
        {
            action = Some(TraceabilityAction::InitializeBaseline);
        }
        ui.separator();
        if ui.button("Copy CSV").clicked() {
            ui.ctx().copy_text(format_suspect_csv(report));
            state.status_msg = Some("Copied Suspect Links CSV to clipboard".to_string());
        }
        if ui.button("Copy Markdown").clicked() {
            ui.ctx().copy_text(format_suspect_markdown(report));
            state.status_msg = Some("Copied Suspect Links Markdown to clipboard".to_string());
        }
        ui.separator();
        ui.label("Search:");
        ui.add(TextEdit::singleline(&mut state.search).desired_width(140.0));
    });

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.status_filter, None, "All");
        for st in [
            SuspectStatus::DirectSuspect,
            SuspectStatus::TransitiveSuspect,
            SuspectStatus::Unbaselined,
            SuspectStatus::Clean,
        ] {
            ui.selectable_value(&mut state.status_filter, Some(st), st.label());
        }
        ui.separator();
        ui.selectable_value(&mut state.kind_filter, None, "All Kinds");
        for k in [
            SuspectLinkKind::Satisfy,
            SuspectLinkKind::Verify,
            SuspectLinkKind::Refine,
            SuspectLinkKind::Derive,
        ] {
            ui.selectable_value(&mut state.kind_filter, Some(k), k.label());
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("Reviewer:");
        ui.add(TextEdit::singleline(&mut state.reviewer_input).desired_width(110.0));
        ui.label("Rationale:");
        ui.add(
            TextEdit::singleline(&mut state.rationale_input)
                .hint_text("Reviewed impact & verified consistency")
                .desired_width(210.0),
        );
        let sel_count = state.selected_links.len();
        if ui
            .add_enabled(
                sel_count > 0,
                Button::new(format!(
                    "{} ({sel_count})",
                    tr(locale, TextKey::TraceActionAckSelected)
                )),
            )
            .clicked()
        {
            action = Some(TraceabilityAction::AcknowledgeLinks {
                link_ids: state.selected_links.iter().cloned().collect(),
                reviewer: effective_reviewer(state),
                rationale: effective_rationale(state),
            });
        }
        let all_suspect_ids: Vec<String> = report
            .links
            .iter()
            .filter(|l| l.status.is_suspect())
            .map(|l| l.id.clone())
            .collect();
        if ui
            .add_enabled(
                !all_suspect_ids.is_empty(),
                Button::new(format!("Acknowledge All Suspect ({})", all_suspect_ids.len())),
            )
            .clicked()
        {
            action = Some(TraceabilityAction::AcknowledgeLinks {
                link_ids: all_suspect_ids,
                reviewer: effective_reviewer(state),
                rationale: effective_rationale(state),
            });
        }
        if ui
            .add_enabled(sel_count > 0, Button::new("Re-flag Selected"))
            .clicked()
        {
            action = Some(TraceabilityAction::ReflagLinks {
                link_ids: state.selected_links.iter().cloned().collect(),
            });
        }
    });
    ui.separator();

    if report.links.is_empty() {
        ui.label(
            RichText::new("No Satisfy, Verify, Refine, or Derive traceability links found.")
                .color(palette.text_muted),
        );
        return action;
    }

    let query = state.search.trim().to_ascii_lowercase();
    ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new("suspect_links_review_grid")
            .striped(true)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Sel").strong());
                ui.label(RichText::new("Kind").strong());
                ui.label(RichText::new("Upstream").strong());
                ui.label(RichText::new("Downstream").strong());
                ui.label(RichText::new("Status").strong());
                ui.label(RichText::new("Propagation Path").strong());
                ui.label(RichText::new("Review / Diff").strong());
                ui.end_row();

                for link in &report.links {
                    if let Some(sf) = state.status_filter {
                        if link.status != sf {
                            continue;
                        }
                    }
                    if let Some(kf) = state.kind_filter {
                        if link.kind != kf {
                            continue;
                        }
                    }
                    if !query.is_empty() && !link_matches_query(link, &query) {
                        continue;
                    }

                    let mut checked = state.selected_links.contains(&link.id);
                    if ui.checkbox(&mut checked, "").changed() {
                        if checked {
                            state.selected_links.insert(link.id.clone());
                        } else {
                            state.selected_links.remove(&link.id);
                        }
                    }

                    ui.label(RichText::new(link.kind.label()).strong());
                    if ui.link(&link.upstream_name).clicked() {
                        action = Some(TraceabilityAction::SelectElement(link.upstream_id.clone()));
                    }
                    if ui.link(&link.downstream_name).clicked() {
                        action = Some(TraceabilityAction::SelectElement(link.downstream_id.clone()));
                    }
                    ui.label(
                        RichText::new(link.status.label())
                            .strong()
                            .color(status_color(link.status, palette)),
                    );
                    ui.label(
                        RichText::new(format!("{} (hop {})", link.propagation_path.join(" -> "), link.hops))
                            .small()
                            .color(palette.text_muted),
                    );
                    ui.horizontal(|ui| {
                        let has_diff = !link.diffs.is_empty() || link.last_review.is_some();
                        if has_diff && ui.small_button("Diff").clicked() {
                            if state.expanded_diff_link.as_deref() == Some(&link.id) {
                                state.expanded_diff_link = None;
                            } else {
                                state.expanded_diff_link = Some(link.id.clone());
                            }
                        }
                        if link.status.is_suspect() && ui.small_button("Ack").clicked() {
                            action = Some(TraceabilityAction::AcknowledgeLinks {
                                link_ids: vec![link.id.clone()],
                                reviewer: effective_reviewer(state),
                                rationale: effective_rationale(state),
                            });
                        }
                        if link.last_review.is_some() && ui.small_button("Re-flag").clicked() {
                            action = Some(TraceabilityAction::ReflagLinks {
                                link_ids: vec![link.id.clone()],
                            });
                        }
                    });
                    ui.end_row();
                }
            });

        if let Some(ref exp_id) = state.expanded_diff_link.clone() {
            if let Some(link) = report.links.iter().find(|l| &l.id == exp_id) {
                ui.separator();
                egui::Frame::group(ui.style())
                    .fill(palette.elevated_bg)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Semantic Diff & Review Details: {} -> {}",
                                    link.upstream_name, link.downstream_name
                                ))
                                .strong(),
                            );
                            if ui.small_button("Close").clicked() {
                                state.expanded_diff_link = None;
                            }
                        });
                        ui.label(
                            RichText::new(format!(
                                "Baseline FP: {}   Current FP: {}",
                                link.baseline_fingerprint.as_deref().unwrap_or("none"),
                                link.current_fingerprint
                            ))
                            .small()
                            .color(palette.text_muted),
                        );
                        if link.diffs.is_empty() {
                            ui.label(
                                RichText::new("No direct field diff on this hop (transitive propagation).")
                                    .color(palette.text_muted),
                            );
                        } else {
                            egui::Grid::new("suspect_diff_detail_grid")
                                .striped(true)
                                .show(ui, |ui| {
                                    ui.strong("Field");
                                    ui.strong("Before (Baseline)");
                                    ui.strong("After (Current)");
                                    ui.end_row();
                                    for d in &link.diffs {
                                        ui.code(&d.field);
                                        ui.label(RichText::new(&d.before).color(palette.danger));
                                        ui.label(RichText::new(&d.after).color(palette.success));
                                        ui.end_row();
                                    }
                                });
                        }
                        if let Some(ref rev) = link.last_review {
                            ui.label(
                                RichText::new(format!(
                                    "Last review by {} ({}): \"{}\"",
                                    rev.reviewer, rev.reviewed_at, rev.rationale
                                ))
                                .small()
                                .color(palette.text_muted),
                            );
                        }
                    });
            }
        }
    });

    action
}

fn effective_reviewer(state: &TraceabilityViewState) -> String {
    let r = state.reviewer_input.trim();
    if r.is_empty() {
        "Reviewer".to_string()
    } else {
        r.to_string()
    }
}

fn effective_rationale(state: &TraceabilityViewState) -> String {
    let r = state.rationale_input.trim();
    if r.is_empty() {
        "Reviewed downstream impact and verified consistency".to_string()
    } else {
        r.to_string()
    }
}

fn link_matches_query(link: &SuspectLinkItem, q: &str) -> bool {
    link.upstream_name.to_ascii_lowercase().contains(q)
        || link.downstream_name.to_ascii_lowercase().contains(q)
        || link.kind.label().to_ascii_lowercase().contains(q)
        || link.status.label().to_ascii_lowercase().contains(q)
        || link
            .propagation_path
            .iter()
            .any(|p| p.to_ascii_lowercase().contains(q))
}
