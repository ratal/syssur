//! Enriched Traceability Matrix & Suspect Links review/acknowledgement workflow panel.

use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{Button, Color32, RichText, ScrollArea, TextEdit, Ui};
use std::collections::BTreeSet;
use syssur_analysis::req_engineering::{
    analyze_requirements, format_req_analysis_csv, format_req_analysis_markdown,
    FormalizationSuggestion, GlossaryEntry, GlossarySource, IdUniquenessStatus,
};
use syssur_analysis::suspect::{
    analyze_suspect_links, format_suspect_csv, format_suspect_markdown, SuspectLinkItem,
    SuspectLinkKind, SuspectReport, SuspectStatus,
};
use syssur_model::{DefinitionGraph, ElementId, RelationshipKind, VerificationStatus};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TraceabilitySubView {
    #[default]
    Matrix,
    SuspectLinks,
    RequirementsQuality,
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
    AssignMissingIds,
    FixDuplicateIds,
    AddGlossaryTerm {
        pkg_id: ElementId,
        entry: GlossaryEntry,
    },
    InsertFormalizedConstraint {
        req_id: ElementId,
        suggestion: FormalizationSuggestion,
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
    pub(crate) req_search: String,
    pub(crate) expanded_formalize_req: Option<ElementId>,
    pub(crate) glossary_term_draft: String,
    pub(crate) glossary_aliases_draft: String,
    pub(crate) glossary_binds_draft: String,
    pub(crate) glossary_unit_draft: String,
    pub(crate) glossary_def_draft: String,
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
            format!(
                "{} ({suspect_cnt})",
                tr(locale, TextKey::TraceSubSuspectLinks)
            )
        } else {
            tr(locale, TextKey::TraceSubSuspectLinks).to_string()
        };
        let sus_text = if suspect_cnt > 0 {
            RichText::new(sus_label).strong().color(palette.warning)
        } else {
            RichText::new(sus_label)
        };
        if ui
            .selectable_label(
                state.sub_view == TraceabilitySubView::SuspectLinks,
                sus_text,
            )
            .clicked()
        {
            state.sub_view = TraceabilitySubView::SuspectLinks;
        }
        ui.selectable_value(
            &mut state.sub_view,
            TraceabilitySubView::RequirementsQuality,
            tr(locale, TextKey::TraceSubReqQuality),
        );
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
        TraceabilitySubView::RequirementsQuality => {
            show_req_quality_subview(ui, graph, state, locale, &palette)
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
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Requirements, Satisfy / Verify / Refine / Derive Links, and Verdicts",
                )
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
                            let txt = format!(
                                "{}: {} -> {}",
                                l.kind.label(),
                                l.upstream_name,
                                l.downstream_name
                            );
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
                egui::Grid::new("verdict_grid")
                    .striped(true)
                    .show(ui, |ui| {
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
            .on_hover_text(
                "Write or update @SuspectBaseline on all upstream elements (Ctrl+Z undoable)",
            )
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
                Button::new(format!(
                    "Acknowledge All Suspect ({})",
                    all_suspect_ids.len()
                )),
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

fn show_req_quality_subview(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TraceabilityViewState,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TraceabilityAction> {
    let mut action: Option<TraceabilityAction> = None;
    let report = analyze_requirements(graph);

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("Requirements: {}", report.items.len())).strong());
        ui.separator();
        ui.label(
            RichText::new(format!("Duplicates: {}", report.duplicate_id_count))
                .strong()
                .color(if report.duplicate_id_count > 0 {
                    palette.danger
                } else {
                    palette.success
                }),
        );
        ui.separator();
        ui.label(
            RichText::new(format!("Missing IDs: {}", report.missing_id_count)).color(
                if report.missing_id_count > 0 {
                    palette.warning
                } else {
                    palette.text_muted
                },
            ),
        );
        ui.separator();
        let score_col = if report.avg_quality_score >= 85 {
            palette.success
        } else if report.avg_quality_score >= 65 {
            palette.warning
        } else {
            palette.danger
        };
        ui.label(
            RichText::new(format!("Avg Quality: {}/100", report.avg_quality_score))
                .strong()
                .color(score_col),
        );
        ui.separator();
        ui.label(
            RichText::new(format!(
                "Formalizable: {}   Glossary: {}",
                report.formalizable_count,
                report.glossary.len()
            ))
            .color(palette.text_muted),
        );
    });

    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(
                report.missing_id_count > 0,
                Button::new(tr(locale, TextKey::TraceActionNumberMissing)),
            )
            .on_hover_text(
                "Assign unique IDs to requirements without short IDs (existing IDs preserved)",
            )
            .clicked()
        {
            action = Some(TraceabilityAction::AssignMissingIds);
        }
        if ui
            .add_enabled(
                report.duplicate_id_count > 0,
                Button::new(tr(locale, TextKey::TraceActionFixDuplicates)),
            )
            .on_hover_text(
                "Keep first occurrence of each duplicate ID and renumber duplicates uniquely",
            )
            .clicked()
        {
            action = Some(TraceabilityAction::FixDuplicateIds);
        }
        ui.separator();
        if ui.button("Copy CSV").clicked() {
            ui.ctx().copy_text(format_req_analysis_csv(&report));
            state.status_msg = Some("Copied Requirements Analysis CSV to clipboard".to_string());
        }
        if ui.button("Copy Markdown").clicked() {
            ui.ctx().copy_text(format_req_analysis_markdown(&report));
            state.status_msg =
                Some("Copied Requirements Analysis Markdown to clipboard".to_string());
        }
        ui.separator();
        ui.label("Search:");
        ui.add(TextEdit::singleline(&mut state.req_search).desired_width(140.0));
    });
    ui.separator();

    let query = state.req_search.trim().to_ascii_lowercase();
    ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if report.items.is_empty() {
                ui.label(
                    RichText::new("No requirements declared in the current workspace.")
                        .color(palette.text_muted),
                );
            } else {
                egui::Grid::new("req_quality_grid")
                    .striped(true)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.strong("ID");
                        ui.strong("Uniqueness");
                        ui.strong("Requirement");
                        ui.strong("Quality");
                        ui.strong("Glossary Terms");
                        ui.strong("Findings / Formalization");
                        ui.end_row();

                        for item in &report.items {
                            if !query.is_empty()
                                && !item.name.to_ascii_lowercase().contains(&query)
                                && !item
                                    .short_id
                                    .as_deref()
                                    .unwrap_or("")
                                    .to_ascii_lowercase()
                                    .contains(&query)
                                && !item
                                    .doc
                                    .as_deref()
                                    .unwrap_or("")
                                    .to_ascii_lowercase()
                                    .contains(&query)
                            {
                                continue;
                            }

                            ui.label(item.short_id.as_deref().unwrap_or("—"));
                            let (st_col, st_lbl) = match item.id_status {
                                IdUniquenessStatus::Unique => (palette.success, "OK"),
                                IdUniquenessStatus::Duplicate => (palette.danger, "DUPLICATE"),
                                IdUniquenessStatus::Missing => (palette.warning, "MISSING"),
                            };
                            ui.label(RichText::new(st_lbl).strong().color(st_col));
                            if ui.link(&item.name).clicked() {
                                action = Some(TraceabilityAction::SelectElement(item.id.clone()));
                            }
                            let q_col = if item.quality_score >= 85 {
                                palette.success
                            } else if item.quality_score >= 65 {
                                palette.warning
                            } else {
                                palette.danger
                            };
                            ui.label(
                                RichText::new(format!("{}/100", item.quality_score))
                                    .strong()
                                    .color(q_col),
                            );
                            ui.label(if item.matched_glossary_terms.is_empty() {
                                "—".to_string()
                            } else {
                                item.matched_glossary_terms.join(", ")
                            });

                            ui.horizontal(|ui| {
                                if !item.suggestions.is_empty()
                                    && ui
                                        .small_button(tr(locale, TextKey::TraceActionFormalize))
                                        .clicked()
                                {
                                    if state.expanded_formalize_req.as_ref() == Some(&item.id) {
                                        state.expanded_formalize_req = None;
                                    } else {
                                        state.expanded_formalize_req = Some(item.id.clone());
                                    }
                                }
                                if item.findings.is_empty() {
                                    ui.label(RichText::new("Clean").small().color(palette.success));
                                } else {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} finding(s)",
                                            item.findings.len()
                                        ))
                                        .small()
                                        .color(palette.warning),
                                    )
                                    .on_hover_text(
                                        item.findings
                                            .iter()
                                            .map(|f| format!("- {}: {}", f.kind.label(), f.message))
                                            .collect::<Vec<_>>()
                                            .join("\n"),
                                    );
                                }
                            });
                            ui.end_row();
                        }
                    });
            }

            if let Some(ref exp_req) = state.expanded_formalize_req.clone() {
                if let Some(item) = report.items.iter().find(|i| &i.id == exp_req) {
                    ui.add_space(6.0);
                    egui::Frame::group(ui.style())
                        .fill(palette.elevated_bg)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Formalize `{}` into Constraint",
                                        item.name
                                    ))
                                    .strong(),
                                );
                                if ui.small_button("Close").clicked() {
                                    state.expanded_formalize_req = None;
                                }
                            });
                            if let Some(ref d) = item.doc {
                                ui.label(RichText::new(d).small().color(palette.text_muted));
                            }
                            for sug in &item.suggestions {
                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.code(&sug.sysml_snippet);
                                    ui.label(
                                        RichText::new(format!("({}%)", sug.confidence_pct))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                    if ui.button("Insert Constraint").clicked() {
                                        action =
                                            Some(TraceabilityAction::InsertFormalizedConstraint {
                                                req_id: item.id.clone(),
                                                suggestion: sug.clone(),
                                            });
                                    }
                                });
                            }
                        });
                }
            }

            ui.add_space(10.0);
            egui::CollapsingHeader::new(format!(
                "Domain Glossary & Model Index ({} term(s))",
                report.glossary.len()
            ))
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Term:");
                    ui.add(
                        TextEdit::singleline(&mut state.glossary_term_draft).desired_width(110.0),
                    );
                    ui.label("Aliases:");
                    ui.add(
                        TextEdit::singleline(&mut state.glossary_aliases_draft)
                            .hint_text("syn1, syn2")
                            .desired_width(110.0),
                    );
                    ui.label("BindsTo:");
                    ui.add(
                        TextEdit::singleline(&mut state.glossary_binds_draft)
                            .hint_text("pt.motor.maxPowerKW")
                            .desired_width(140.0),
                    );
                    ui.label("Unit:");
                    ui.add(
                        TextEdit::singleline(&mut state.glossary_unit_draft)
                            .hint_text("kW")
                            .desired_width(50.0),
                    );
                    let can_add =
                        !state.glossary_term_draft.trim().is_empty() && !graph.packages.is_empty();
                    if ui
                        .add_enabled(can_add, Button::new("+ Add @GlossaryTerm"))
                        .clicked()
                    {
                        if let Some(pkg_id) = graph.packages.keys().next().cloned() {
                            let aliases: Vec<String> = state
                                .glossary_aliases_draft
                                .split([',', ';'])
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                            action = Some(TraceabilityAction::AddGlossaryTerm {
                                pkg_id,
                                entry: GlossaryEntry {
                                    term: state.glossary_term_draft.trim().to_string(),
                                    aliases,
                                    definition: state.glossary_def_draft.trim().to_string(),
                                    binds_to: state.glossary_binds_draft.trim().to_string(),
                                    unit: state.glossary_unit_draft.trim().to_string(),
                                    category: "Domain".to_string(),
                                    source: GlossarySource::Metadata,
                                    element_id: None,
                                },
                            });
                            state.glossary_term_draft.clear();
                            state.glossary_aliases_draft.clear();
                            state.glossary_binds_draft.clear();
                            state.glossary_unit_draft.clear();
                            state.glossary_def_draft.clear();
                        }
                    }
                });
                ui.add_space(4.0);
                if !report.glossary.is_empty() {
                    egui::Grid::new("req_glossary_grid")
                        .striped(true)
                        .spacing([10.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong("Term");
                            ui.strong("Aliases");
                            ui.strong("BindsTo");
                            ui.strong("Unit");
                            ui.strong("Source");
                            ui.end_row();
                            for g in &report.glossary {
                                ui.label(RichText::new(&g.term).strong());
                                ui.label(if g.aliases.is_empty() {
                                    "—".to_string()
                                } else {
                                    g.aliases.join(", ")
                                });
                                ui.code(&g.binds_to);
                                ui.label(if g.unit.is_empty() { "—" } else { &g.unit });
                                ui.label(
                                    RichText::new(g.source.label())
                                        .small()
                                        .color(palette.text_muted),
                                );
                                ui.end_row();
                            }
                        });
                }
            });
        });

    action
}
