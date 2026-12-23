use super::super::VerificationFilter;
use super::VerificationMetrics;
use crate::app::SyssurApp;
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use egui::{Color32, RichText, Ui};
use syssur_model::{ElementId, VerificationStatus};

fn status_badge(ui: &mut Ui, status: &VerificationStatus, locale: Locale) {
    match status {
        VerificationStatus::Satisfied => {
            ui.label(
                RichText::new(tr(locale, TextKey::VerdictSatisfied))
                    .color(Color32::from_rgb(90, 215, 130)),
            );
        }
        VerificationStatus::Violated => {
            ui.label(
                RichText::new(tr(locale, TextKey::VerdictViolated))
                    .color(Color32::from_rgb(245, 100, 100)),
            );
        }
        VerificationStatus::Undecided(reason) => {
            let msg = tr_args(
                locale,
                "verdict-undecided",
                &[("reason", FluentValue::from(reason.as_str()))],
            );
            ui.label(RichText::new(msg).color(Color32::from_rgb(240, 190, 85)));
        }
    }
}

fn verdict_rank_matches(
    filter: VerificationFilter,
    is_linked: bool,
    status: Option<&VerificationStatus>,
) -> bool {
    match filter {
        VerificationFilter::All => true,
        VerificationFilter::Violated => matches!(status, Some(VerificationStatus::Violated)),
        VerificationFilter::Satisfied => matches!(status, Some(VerificationStatus::Satisfied)),
        VerificationFilter::Undecided => matches!(status, Some(VerificationStatus::Undecided(_))),
        VerificationFilter::Unlinked => !is_linked,
    }
}

pub(super) fn show(
    ui: &mut Ui,
    app: &mut SyssurApp,
    locale: Locale,
    metrics: &VerificationMetrics,
) {
    let satisfied_reqs = &metrics.satisfied_reqs;
    let verified_reqs = &metrics.verified_reqs;
    let linked_reqs = &metrics.linked_reqs;
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.strong(tr(locale, TextKey::VerifyReqsHeading));
        ui.selectable_value(
            &mut app.panels.verification.filter,
            VerificationFilter::All,
            tr(locale, TextKey::VerifyFilterAll),
        );
        ui.selectable_value(
            &mut app.panels.verification.filter,
            VerificationFilter::Violated,
            tr(locale, TextKey::VerdictViolated),
        );
        ui.selectable_value(
            &mut app.panels.verification.filter,
            VerificationFilter::Satisfied,
            tr(locale, TextKey::VerdictSatisfied),
        );
        ui.selectable_value(
            &mut app.panels.verification.filter,
            VerificationFilter::Undecided,
            tr(locale, TextKey::VerdictUndecidedShort),
        );
        ui.selectable_value(
            &mut app.panels.verification.filter,
            VerificationFilter::Unlinked,
            tr(locale, TextKey::VerifyFilterUnlinked),
        );
    });

    let mut jump_req: Option<(String, usize, usize)> = None;
    let mut select_req: Option<ElementId> = None;

    egui::Grid::new("verify_req_grid")
        .striped(true)
        .show(ui, |ui| {
            ui.strong(tr(locale, TextKey::VerifyColId));
            ui.strong(tr(locale, TextKey::VerifyColRequirement));
            ui.strong(tr(locale, TextKey::VerifyColCoverage));
            ui.strong(tr(locale, TextKey::VerifyColLinkedElements));
            ui.strong(tr(locale, TextKey::VerifyColVerdict));
            ui.strong(tr(locale, TextKey::VerifyColSource));
            ui.end_row();

            for req in app.graph.requirements.values() {
                let is_linked = linked_reqs.contains(req.name.as_str());
                let req_verdict = app.graph.verdicts.iter().find(|v| {
                    v.context.as_deref().is_some_and(|ctx_name| {
                        let ctx_short = ctx_name.rsplit("::").next().unwrap_or(ctx_name);
                        ctx_short.eq_ignore_ascii_case(&req.name)
                    })
                });
                if !verdict_rank_matches(
                    app.panels.verification.filter,
                    is_linked,
                    req_verdict.map(|v| &v.status),
                ) {
                    continue;
                }

                ui.label(req.short_id.as_deref().unwrap_or("-"));
                if ui.selectable_label(false, &req.name).clicked() {
                    select_req = Some(req.id.clone());
                }
                let cov_lbl = match (
                    satisfied_reqs.contains(req.name.as_str()),
                    verified_reqs.contains(req.name.as_str()),
                ) {
                    (true, true) => tr(locale, TextKey::VerifyCovSatVer),
                    (true, false) => tr(locale, TextKey::VerdictSatisfied),
                    (false, true) => tr(locale, TextKey::VerifyCovVerified),
                    (false, false) => tr(locale, TextKey::VerifyCovOpen),
                };
                ui.label(cov_lbl);

                let targets: Vec<String> = app
                    .graph
                    .trace_links
                    .iter()
                    .filter(|l| l.requirement.short_name() == req.name)
                    .map(|l| format!("{:?}: {}", l.kind, l.target))
                    .collect();
                ui.label(if targets.is_empty() {
                    "-".to_string()
                } else {
                    targets.join(", ")
                });

                if let Some(v) = req_verdict {
                    status_badge(ui, &v.status, locale);
                } else {
                    ui.label("-");
                }

                if ui.small_button(&req.span.file).clicked() {
                    jump_req = Some((req.span.file.clone(), req.span.start, req.span.end));
                    select_req = Some(req.id.clone());
                }
                ui.end_row();
            }
        });

    if let Some(id) = select_req {
        app.inspector.selected_target = SelectedTarget::Element(id);
    }
    if let Some((file, start, end)) = jump_req {
        if app.collab.files.contains_key(&file) {
            app.active_file = file.clone();
            app.inspector.open = true;
            app.inspector.tab = InspectorTab::Code;
            app.inspector.draft.code_editor.pending_jump = Some((file, start, end));
        }
    }
}
