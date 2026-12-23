use super::VerificationMetrics;
use crate::app::SyssurApp;
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use egui::{Color32, RichText, Ui};

fn kpi_card(ui: &mut Ui, title: &str, value: &str, sub: &str, accent: Color32) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(145.0);
            ui.label(RichText::new(title).small().weak());
            ui.label(RichText::new(value).size(18.0).strong().color(accent));
            ui.label(RichText::new(sub).small().weak());
        });
}

pub(super) fn show(ui: &mut Ui, app: &SyssurApp, locale: Locale, metrics: &VerificationMetrics) {
    let total_reqs = metrics.total_reqs;
    let sat_cov_cnt = metrics.sat_cov_cnt;
    let ver_cov_cnt = metrics.ver_cov_cnt;
    let sat_pct = metrics.sat_pct;
    let ver_pct = metrics.ver_pct;
    let c_sat = metrics.c_sat;
    let c_viol = metrics.c_viol;
    let c_undec = metrics.c_undec;
    let diag_err = metrics.diag_err;
    let diag_warn = metrics.diag_warn;

    let sat_ratio = tr_args(
        locale,
        "verify-reqs-ratio",
        &[
            ("covered", FluentValue::from(sat_cov_cnt)),
            ("total", FluentValue::from(total_reqs)),
        ],
    );
    let ver_ratio = tr_args(
        locale,
        "verify-reqs-ratio",
        &[
            ("covered", FluentValue::from(ver_cov_cnt)),
            ("total", FluentValue::from(total_reqs)),
        ],
    );
    let eval_sub = tr_args(
        locale,
        "verify-total-evaluated",
        &[("count", FluentValue::from(app.graph.verdicts.len()))],
    );
    let msg_sub = tr_args(
        locale,
        "verify-total-messages",
        &[("count", FluentValue::from(app.graph.diagnostics.len()))],
    );
    ui.horizontal_wrapped(|ui| {
        kpi_card(
            ui,
            tr(locale, TextKey::VerifySatisfyCoverage),
            &format!("{sat_pct:.0}%"),
            &sat_ratio,
            if total_reqs > 0 && sat_cov_cnt == total_reqs {
                Color32::from_rgb(90, 215, 130)
            } else {
                Color32::from_rgb(130, 195, 255)
            },
        );
        kpi_card(
            ui,
            tr(locale, TextKey::VerifyVerifyCoverage),
            &format!("{ver_pct:.0}%"),
            &ver_ratio,
            if total_reqs > 0 && ver_cov_cnt == total_reqs {
                Color32::from_rgb(90, 215, 130)
            } else {
                Color32::from_rgb(240, 190, 85)
            },
        );
        kpi_card(
            ui,
            tr(locale, TextKey::VerifyConstraints),
            &format!("{c_sat}S / {c_viol}V / {c_undec}U"),
            &eval_sub,
            if c_viol > 0 {
                Color32::from_rgb(245, 100, 100)
            } else if c_undec > 0 {
                Color32::from_rgb(240, 190, 85)
            } else {
                Color32::from_rgb(90, 215, 130)
            },
        );
        kpi_card(
            ui,
            tr(locale, TextKey::Diagnostics),
            &format!("{diag_err}E / {diag_warn}W"),
            &msg_sub,
            if diag_err > 0 {
                Color32::from_rgb(245, 100, 100)
            } else if diag_warn > 0 {
                Color32::from_rgb(240, 190, 85)
            } else {
                Color32::from_rgb(90, 215, 130)
            },
        );
    });
}
