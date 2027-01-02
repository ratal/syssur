//! Model Health & Metrics Analytics Dashboard view.
//!
//! Renders overall score ring + letter grade + 5 dimension bars, 3×2 KPI cards,
//! element-kind breakdown strip, and clickable prioritized recommendations.

use super::ViewScope;
use crate::ui::theme::ThemePalette;
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Stroke, Ui, Vec2,
};
use syssur_analysis::analytics::{
    compute_model_analytics, format_analytics_json, format_analytics_markdown,
    RecommendationSeverity,
};
use syssur_model::{DefinitionGraph, ElementId};

#[derive(Clone, Debug, Default)]
pub(crate) struct AnalyticsViewState {
    pub(crate) expanded_rec: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AnalyticsAction {
    pub(crate) selected: Option<ElementId>,
    pub(crate) status_msg: Option<String>,
}

fn score_color(score: u8, palette: &ThemePalette) -> Color32 {
    if score >= 80 {
        palette.success
    } else if score >= 60 {
        palette.warning
    } else {
        palette.danger
    }
}

fn paint_score_ring(ui: &mut Ui, score: u8, grade: &str, palette: &ThemePalette) {
    let size = Vec2::splat(112.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    let c = rect.center();
    let r = 46.0;
    let ring_w = 8.5;
    let col = score_color(score, palette);

    painter.circle_stroke(c, r, Stroke::new(ring_w, palette.border_hairline));
    let segs = 48;
    let active_segs = ((score as f32 / 100.0) * segs as f32).round() as usize;
    let start = -std::f32::consts::FRAC_PI_2;
    let step = std::f32::consts::TAU / segs as f32;
    for i in 0..active_segs {
        let a0 = start + i as f32 * step;
        let a1 = a0 + step + 0.015;
        let p0 = Pos2::new(c.x + a0.cos() * r, c.y + a0.sin() * r);
        let p1 = Pos2::new(c.x + a1.cos() * r, c.y + a1.sin() * r);
        painter.line_segment([p0, p1], Stroke::new(ring_w, col));
    }
    painter.text(
        Pos2::new(c.x, c.y - 6.0),
        Align2::CENTER_CENTER,
        grade,
        FontId::proportional(28.0),
        col,
    );
    painter.text(
        Pos2::new(c.x, c.y + 18.0),
        Align2::CENTER_CENTER,
        format!("{score}%"),
        FontId::proportional(12.0),
        palette.text_muted,
    );
}

fn paint_dimension_bar(ui: &mut Ui, label: &str, score: u8, palette: &ThemePalette) {
    ui.horizontal(|ui| {
        ui.allocate_ui(Vec2::new(100.0, 16.0), |ui| {
            ui.label(RichText::new(label).small().color(palette.text_muted));
        });
        let bar_w = (ui.available_width() - 34.0).max(60.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 8.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 4.0, palette.border_hairline);
        let fill_w = rect.width() * (score as f32 / 100.0);
        let frect = Rect::from_min_size(rect.min, Vec2::new(fill_w.max(2.0), rect.height()));
        ui.painter()
            .rect_filled(frect, 4.0, score_color(score, palette));
        ui.label(
            RichText::new(score.to_string())
                .small()
                .strong()
                .color(score_color(score, palette)),
        );
    });
}

fn kpi_card(
    ui: &mut Ui,
    title: &str,
    value: &str,
    sub: &str,
    accent: Color32,
    palette: &ThemePalette,
) {
    egui::Frame::new()
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_min_width(150.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(title.to_ascii_uppercase())
                        .small()
                        .color(palette.text_muted),
                );
                ui.label(RichText::new(value).size(24.0).strong().color(accent));
                if !sub.is_empty() {
                    ui.label(RichText::new(sub).small().color(palette.text_muted));
                }
            });
        });
}

pub(crate) fn show_analytics_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut AnalyticsViewState,
) -> AnalyticsAction {
    let mut action = AnalyticsAction::default();
    let palette = ThemePalette::from_visuals(ui.visuals());
    let scope_prefix = match scope {
        ViewScope::AdHocRoot(id) => Some(id.as_str()),
        ViewScope::Workspace | ViewScope::SysmlView(_) => None,
    };
    let a = compute_model_analytics(graph, scope_prefix);

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Model Analytics").size(16.0).strong());
        ui.label(RichText::new(format!("· {}", a.scope_label)).weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Export JSON").clicked() {
                let json = format_analytics_json(&a);
                action.status_msg =
                    Some(crate::io::export_text_ext("analytics.json", "json", &json));
            }
            if ui.button("Export MD").clicked() {
                let md = format_analytics_markdown(&a);
                action.status_msg = Some(crate::io::export_text_ext("analytics.md", "md", &md));
            }
        });
    });
    ui.separator();

    ScrollArea::vertical().show(ui, |ui| {
        // Top overview: Score ring + 5 dimension bars | 3×2 KPI cards
        ui.horizontal_top(|ui| {
            egui::Frame::new()
                .fill(palette.elevated_bg)
                .stroke(Stroke::new(1.0, palette.border_hairline))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(250.0);
                    ui.vertical(|ui| {
                        ui.vertical_centered(|ui| {
                            paint_score_ring(ui, a.overall_score, &a.grade, &palette);
                        });
                        ui.add_space(6.0);
                        paint_dimension_bar(ui, "Structure", a.dimensions.structure, &palette);
                        paint_dimension_bar(
                            ui,
                            "Completeness",
                            a.dimensions.completeness,
                            &palette,
                        );
                        paint_dimension_bar(ui, "Complexity", a.dimensions.complexity, &palette);
                        paint_dimension_bar(
                            ui,
                            "Traceability",
                            a.dimensions.traceability,
                            &palette,
                        );
                        paint_dimension_bar(
                            ui,
                            "Maintainability",
                            a.dimensions.maintainability,
                            &palette,
                        );
                    });
                });

            ui.add_space(8.0);
            ui.vertical(|ui| {
                let req_sub = (a.requirements_satisfied * 100)
                    .checked_div(a.requirements_total)
                    .map_or_else(
                        || "No requirements in scope".to_string(),
                        |pct| format!("{pct}% satisfied · {} orphaned", a.requirements_orphaned),
                    );
                egui::Grid::new("analytics_kpi_grid")
                    .spacing(Vec2::new(10.0, 10.0))
                    .show(ui, |ui| {
                        kpi_card(
                            ui,
                            "Total Elements",
                            &a.total_elements.to_string(),
                            "",
                            palette.info,
                            &palette,
                        );
                        kpi_card(
                            ui,
                            "Relationships",
                            &a.total_relationships.to_string(),
                            "",
                            palette.accent,
                            &palette,
                        );
                        kpi_card(
                            ui,
                            "Max Depth",
                            &a.max_depth.to_string(),
                            "",
                            palette.warning,
                            &palette,
                        );
                        ui.end_row();
                        kpi_card(
                            ui,
                            "Requirements",
                            &a.requirements_total.to_string(),
                            &req_sub,
                            palette.success,
                            &palette,
                        );
                        kpi_card(
                            ui,
                            "Complexity Hotspots",
                            &a.complexity_hotspots.len().to_string(),
                            ">10 children or >8 links",
                            if a.complexity_hotspots.is_empty() {
                                palette.success
                            } else {
                                palette.danger
                            },
                            &palette,
                        );
                        kpi_card(
                            ui,
                            "Diagnostics",
                            &(a.error_count + a.warning_count).to_string(),
                            &format!("{} err · {} warn", a.error_count, a.warning_count),
                            if a.error_count > 0 {
                                palette.danger
                            } else if a.warning_count > 0 {
                                palette.warning
                            } else {
                                palette.success
                            },
                            &palette,
                        );
                        ui.end_row();
                    });
            });
        });

        ui.add_space(10.0);
        // Element kind distribution strip
        egui::Frame::new()
            .fill(palette.panel_bg)
            .stroke(Stroke::new(1.0, palette.border_hairline))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Breakdown:");
                    for (lbl, cnt) in [
                        ("Packages", a.kind_counts.packages),
                        ("Part Defs", a.kind_counts.part_defs),
                        ("Part Usages", a.kind_counts.part_usages),
                        ("Ports", a.kind_counts.ports),
                        ("Actions", a.kind_counts.actions),
                        ("States", a.kind_counts.states),
                        ("Sequences", a.kind_counts.sequences),
                        ("Requirements", a.kind_counts.requirements),
                        ("Use Cases", a.kind_counts.use_cases),
                        ("Constraints", a.kind_counts.constraints),
                    ] {
                        if cnt > 0 {
                            ui.label(RichText::new(format!("{lbl}: {cnt}")).small());
                        }
                    }
                });
            });

        ui.add_space(12.0);
        ui.label(RichText::new(format!("Recommendations ({})", a.recommendations.len())).strong());
        if a.recommendations.is_empty() {
            ui.label(
                RichText::new("No issues detected — model health looks great.")
                    .color(palette.success),
            );
        }
        for (idx, rec) in a.recommendations.iter().enumerate() {
            let (sev_col, sev_lbl) = match rec.severity {
                RecommendationSeverity::High => (palette.danger, "HIGH"),
                RecommendationSeverity::Medium => (palette.warning, "MEDIUM"),
                RecommendationSeverity::Low => (palette.info, "LOW"),
            };
            let is_open = state.expanded_rec == Some(idx);
            egui::Frame::new()
                .fill(sev_col.gamma_multiply(if palette.is_dark { 0.12 } else { 0.08 }))
                .stroke(Stroke::new(1.0, sev_col.gamma_multiply(0.45)))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let resp = ui.selectable_label(is_open, RichText::new(&rec.title).strong());
                        if resp.clicked() {
                            state.expanded_rec = if is_open { None } else { Some(idx) };
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(sev_lbl).small().strong().color(sev_col));
                        });
                    });
                    ui.label(RichText::new(&rec.detail).small());
                    ui.label(
                        RichText::new(&rec.impact)
                            .small()
                            .italics()
                            .color(palette.text_muted),
                    );
                    if !rec.targets.is_empty() && (is_open || rec.targets.len() <= 5) {
                        ui.horizontal_wrapped(|ui| {
                            for tid in &rec.targets {
                                if ui.small_button(tid.short_name()).clicked() {
                                    action.selected = Some(tid.clone());
                                }
                            }
                        });
                    }
                });
            ui.add_space(6.0);
        }
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_text_positions(shape: &egui::Shape, text: &str, positions: &mut Vec<Pos2>) {
        match shape {
            egui::Shape::Text(shape) if shape.galley.text() == text => positions.push(shape.pos),
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_text_positions(shape, text, positions);
                }
            }
            _ => {}
        }
    }

    fn rendered_text_position(output: &egui::FullOutput, text: &str) -> Pos2 {
        let mut positions = Vec::new();
        for clipped in &output.shapes {
            collect_text_positions(&clipped.shape, text, &mut positions);
        }
        assert_eq!(
            positions.len(),
            1,
            "expected one rendered occurrence of {text:?}, got {positions:?}"
        );
        positions[0]
    }

    fn test_input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1120.0, 720.0))),
            ..Default::default()
        }
    }

    #[test]
    fn analytics_dimensions_render_as_separate_vertical_rows() {
        let ctx = egui::Context::default();
        let graph = DefinitionGraph::default();
        let mut state = AnalyticsViewState::default();

        let mut warmup = ctx.run_ui(test_input(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_analytics_view(ui, &graph, &ViewScope::Workspace, &mut state);
            });
        });
        warmup.textures_delta.clear();
        let mut output = ctx.run_ui(test_input(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_analytics_view(ui, &graph, &ViewScope::Workspace, &mut state);
            });
        });
        output.textures_delta.clear();

        let labels = [
            "Structure",
            "Completeness",
            "Complexity",
            "Traceability",
            "Maintainability",
        ];
        let positions = labels.map(|label| rendered_text_position(&output, label));

        for window in positions.windows(2) {
            assert!(
                window[1].y > window[0].y,
                "dimension rows overlap: {labels:?} rendered at {positions:?}"
            );
            assert!(
                (window[1].x - window[0].x).abs() < 0.5,
                "dimension rows are not vertically aligned: {labels:?} rendered at {positions:?}"
            );
        }
    }

    #[test]
    fn analytics_kpi_card_stacks_title_value_and_caption() {
        let ctx = egui::Context::default();

        let mut warmup = ctx.run_ui(test_input(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let palette = ThemePalette::from_visuals(ui.visuals());
                egui::Grid::new("analytics_kpi_layout_test").show(ui, |ui| {
                    kpi_card(
                        ui,
                        "Layout title",
                        "Layout value",
                        "Layout caption",
                        palette.info,
                        &palette,
                    );
                });
            });
        });
        warmup.textures_delta.clear();
        let mut output = ctx.run_ui(test_input(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let palette = ThemePalette::from_visuals(ui.visuals());
                egui::Grid::new("analytics_kpi_layout_test").show(ui, |ui| {
                    kpi_card(
                        ui,
                        "Layout title",
                        "Layout value",
                        "Layout caption",
                        palette.info,
                        &palette,
                    );
                });
            });
        });
        output.textures_delta.clear();

        let title = rendered_text_position(&output, "LAYOUT TITLE");
        let value = rendered_text_position(&output, "Layout value");
        let caption = rendered_text_position(&output, "Layout caption");
        assert!(
            title.y < value.y && value.y < caption.y,
            "KPI text overlaps instead of stacking: title={title:?}, value={value:?}, caption={caption:?}"
        );
        assert!(
            (title.x - value.x).abs() < 0.5 && (value.x - caption.x).abs() < 0.5,
            "KPI text is not vertically aligned: title={title:?}, value={value:?}, caption={caption:?}"
        );
    }
}
