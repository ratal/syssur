mod overview;
mod requirements;
mod solver;
mod workbench;

use crate::app::SyssurApp;
use egui::{ScrollArea, Ui};
use std::collections::BTreeSet;
use syssur_model::{DiagnosticSeverity, VerificationStatus};

pub(super) struct VerificationMetrics {
    pub(super) total_reqs: usize,
    pub(super) satisfied_reqs: BTreeSet<String>,
    pub(super) verified_reqs: BTreeSet<String>,
    pub(super) linked_reqs: BTreeSet<String>,
    pub(super) sat_cov_cnt: usize,
    pub(super) ver_cov_cnt: usize,
    pub(super) sat_pct: f64,
    pub(super) ver_pct: f64,
    pub(super) c_sat: usize,
    pub(super) c_viol: usize,
    pub(super) c_undec: usize,
    pub(super) diag_err: usize,
    pub(super) diag_warn: usize,
}

impl VerificationMetrics {
    fn collect(app: &SyssurApp) -> Self {
        let total_reqs = app.graph.requirements.len();
        let satisfied_reqs: BTreeSet<String> = app
            .graph
            .trace_links
            .iter()
            .filter(|link| link.kind == syssur_model::RelationshipKind::Satisfy && !link.is_negated)
            .map(|link| link.requirement.short_name().to_string())
            .collect();
        let verified_reqs: BTreeSet<String> = app
            .graph
            .trace_links
            .iter()
            .filter(|link| link.kind == syssur_model::RelationshipKind::Verify && !link.is_negated)
            .map(|link| link.requirement.short_name().to_string())
            .collect();
        let linked_reqs: BTreeSet<String> = app
            .graph
            .trace_links
            .iter()
            .filter(|link| {
                matches!(
                    link.kind,
                    syssur_model::RelationshipKind::Satisfy
                        | syssur_model::RelationshipKind::Verify
                        | syssur_model::RelationshipKind::Allocate
                )
            })
            .map(|link| link.requirement.short_name().to_string())
            .collect();
        let sat_cov_cnt = app
            .graph
            .requirements
            .values()
            .filter(|req| satisfied_reqs.contains(req.name.as_str()))
            .count();
        let ver_cov_cnt = app
            .graph
            .requirements
            .values()
            .filter(|req| verified_reqs.contains(req.name.as_str()))
            .count();
        let sat_pct = if total_reqs > 0 {
            sat_cov_cnt as f64 / total_reqs as f64 * 100.0
        } else {
            100.0
        };
        let ver_pct = if total_reqs > 0 {
            ver_cov_cnt as f64 / total_reqs as f64 * 100.0
        } else {
            100.0
        };
        let c_sat = app
            .graph
            .verdicts
            .iter()
            .filter(|v| matches!(v.status, VerificationStatus::Satisfied))
            .count();
        let c_viol = app
            .graph
            .verdicts
            .iter()
            .filter(|v| matches!(v.status, VerificationStatus::Violated))
            .count();
        let c_undec = app
            .graph
            .verdicts
            .iter()
            .filter(|v| matches!(v.status, VerificationStatus::Undecided(_)))
            .count();
        let diag_err = app
            .graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .count();
        let diag_warn = app
            .graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Warning)
            .count();
        Self {
            total_reqs,
            satisfied_reqs,
            verified_reqs,
            linked_reqs,
            sat_cov_cnt,
            ver_cov_cnt,
            sat_pct,
            ver_pct,
            c_sat,
            c_viol,
            c_undec,
            diag_err,
            diag_warn,
        }
    }
}

pub(crate) fn show_verification_panel(ui: &mut Ui, app: &mut SyssurApp) {
    let ctx = ui.ctx().clone();
    let locale = app.settings.locale;
    let metrics = VerificationMetrics::collect(app);
    ScrollArea::vertical().show(ui, |ui| {
        overview::show(ui, app, locale, &metrics);
        solver::show(ui, app, locale, &ctx);
        requirements::show(ui, app, locale, &metrics);
        workbench::show(ui, app, locale);
    });
}
