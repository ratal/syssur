//! Hierarchical collapsible Relationship Heatmap Matrix UI renderer.
//!
//! Groups elements by containment hierarchy on both rows and columns, lets users
//! expand/collapse any package or composite element independently (`▸`/`▾`), rolls
//! up link counts into collapsed parent cells with heat-intensity shading, and
//! provides 1-click presets (including `Allocations`).

mod model;

use model::{
    build_heatmap_model, format_heatmap_csv, format_heatmap_markdown, HeatmapAxisFilter,
    HeatmapModel, HeatmapOrder, HeatmapPreset, HeatmapRelFilter,
};
pub(crate) use model::{HeatmapAction, HeatmapViewState};

use super::ViewScope;
use crate::ui::theme::ThemePalette;
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use syssur_model::DefinitionGraph;

fn draw_heatmap_toolbar(
    ui: &mut Ui,
    state: &mut HeatmapViewState,
    model: &HeatmapModel,
    action: &mut HeatmapAction,
) {
    ui.horizontal_wrapped(|ui| {
        for (preset, lbl) in [
            (HeatmapPreset::All, "All"),
            (HeatmapPreset::Allocations, "Allocations"),
            (HeatmapPreset::SatisfyVerify, "Satisfy & Verify"),
            (HeatmapPreset::ConnectionsFlows, "Connections"),
            (HeatmapPreset::StructureTyping, "Typing"),
        ] {
            if ui.selectable_label(state.preset == preset, lbl).clicked() {
                state.apply_preset(preset);
            }
        }
        ui.separator();
        egui::ComboBox::from_id_salt("hm_rows")
            .selected_text(format!("Rows: {}", state.row_filter.label()))
            .width(120.0)
            .show_ui(ui, |ui| {
                for opt in HeatmapAxisFilter::ALL {
                    ui.selectable_value(&mut state.row_filter, opt, opt.label());
                }
            });
        egui::ComboBox::from_id_salt("hm_cols")
            .selected_text(format!("Cols: {}", state.col_filter.label()))
            .width(120.0)
            .show_ui(ui, |ui| {
                for opt in HeatmapAxisFilter::ALL {
                    ui.selectable_value(&mut state.col_filter, opt, opt.label());
                }
            });
        egui::ComboBox::from_id_salt("hm_rel")
            .selected_text(format!("Rel: {}", state.rel_filter.label()))
            .width(120.0)
            .show_ui(ui, |ui| {
                for opt in HeatmapRelFilter::ALL {
                    ui.selectable_value(&mut state.rel_filter, opt, opt.label());
                }
            });
        egui::ComboBox::from_id_salt("hm_ord")
            .selected_text(match state.order {
                HeatmapOrder::Hierarchy => "Order: Hierarchy",
                HeatmapOrder::MostLinked => "Order: Most linked",
            })
            .width(130.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.order, HeatmapOrder::Hierarchy, "Hierarchy");
                ui.selectable_value(&mut state.order, HeatmapOrder::MostLinked, "Most linked");
            });
        ui.checkbox(&mut state.hide_empty, "Hide empty");
        if ui.button("Expand all").clicked() {
            state.expanded_rows = model.all_containers.clone();
            state.expanded_cols = model.all_containers.clone();
        }
        if ui.button("Collapse all").clicked() {
            state.expanded_rows.clear();
            state.expanded_cols.clear();
        }
        if ui.button("CSV").clicked() {
            let csv = format_heatmap_csv(model);
            action.status_msg = Some(crate::io::export_text_ext("heatmap.csv", "csv", &csv));
        }
        if ui.button("MD").clicked() {
            let md = format_heatmap_markdown(model);
            action.status_msg = Some(crate::io::export_text_ext("heatmap.md", "md", &md));
        }
        ui.label(
            RichText::new(format!(
                "{} rows · {} cols · {} links",
                model.rows.len(),
                model.cols.len(),
                model.total_links
            ))
            .small()
            .weak(),
        );
    });
}

struct HeatmapGridGeom {
    origin: Pos2,
    row_hdr_w: f32,
    col_w: f32,
    col_hdr_h: f32,
    max_cols: usize,
}

fn draw_col_headers(
    ui: &mut Ui,
    painter: &egui::Painter,
    geom: &HeatmapGridGeom,
    model: &HeatmapModel,
    state: &mut HeatmapViewState,
    palette: &ThemePalette,
    action: &mut HeatmapAction,
) {
    for (ci, col) in model.cols.iter().take(geom.max_cols).enumerate() {
        let x = geom.origin.x + geom.row_hdr_w + ci as f32 * geom.col_w;
        let hrect = Rect::from_min_size(
            Pos2::new(x, geom.origin.y),
            Vec2::new(geom.col_w, geom.col_hdr_h),
        );
        let resp = ui.interact(hrect, ui.scope_id().with(("hm_c", &col.id)), Sense::click());
        if resp.hovered() {
            painter.rect_filled(hrect, 0.0, palette.accent_soft.gamma_multiply(0.5));
        }
        let glyph = if col.has_children {
            if col.is_expanded {
                "▾"
            } else {
                "▸"
            }
        } else {
            ""
        };
        let short: String = col.label.chars().take(12).collect();
        let text_galley = painter.layout_no_wrap(
            format!("{glyph}{short}"),
            FontId::proportional(11.0),
            if col.has_children {
                palette.text_primary
            } else {
                palette.text_muted
            },
        );
        painter.add(egui::epaint::TextShape {
            pos: Pos2::new(hrect.center().x - 5.0, hrect.bottom() - 8.0),
            galley: text_galley,
            underline: Stroke::NONE,
            fallback_color: palette.text_primary,
            override_text_color: None,
            opacity_factor: 1.0,
            angle: -std::f32::consts::FRAC_PI_2,
        });
        painter.rect_stroke(
            hrect,
            0.0,
            Stroke::new(0.5, palette.border_hairline),
            egui::StrokeKind::Inside,
        );
        if resp.clicked() {
            if col.has_children {
                if col.is_expanded {
                    state.expanded_cols.remove(&col.id);
                } else {
                    state.expanded_cols.insert(col.id.clone());
                }
            } else {
                action.selected = Some(col.id.clone());
            }
        }
        resp.on_hover_text(format!("{} ({} children)", col.id, col.child_count));
    }
}

pub(crate) fn show_heatmap_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut HeatmapViewState,
) -> HeatmapAction {
    let mut action = HeatmapAction::default();
    let palette = ThemePalette::from_visuals(ui.visuals());
    let model = build_heatmap_model(graph, scope, state);

    draw_heatmap_toolbar(ui, state, &model, &mut action);
    ui.separator();

    if model.rows.is_empty() || model.cols.is_empty() {
        ui.label(RichText::new("No elements match the active heatmap filters.").weak());
        return action;
    }

    let max_cols = model.cols.len().min(60);
    let max_rows = model.rows.len().min(120);
    let row_hdr_w = 210.0;
    let col_w = 34.0;
    let cell_h = 26.0;
    let col_hdr_h = 92.0;

    ScrollArea::both().show(ui, |ui| {
        let total_w = row_hdr_w + max_cols as f32 * col_w + 54.0;
        let total_h = col_hdr_h + max_rows as f32 * cell_h + 34.0;
        let (outer, _resp) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
        let painter = ui.painter_at(outer);
        let origin = outer.min;

        let geom = HeatmapGridGeom {
            origin,
            row_hdr_w,
            col_w,
            col_hdr_h,
            max_cols,
        };
        draw_col_headers(ui, &painter, &geom, &model, state, &palette, &mut action);

        let max_rt = model.row_totals.iter().copied().max().unwrap_or(1) as f32;
        for (ri, row) in model.rows.iter().take(max_rows).enumerate() {
            let y = origin.y + col_hdr_h + ri as f32 * cell_h;
            let rrect = Rect::from_min_size(Pos2::new(origin.x, y), Vec2::new(row_hdr_w, cell_h));
            let rresp = ui.interact(rrect, ui.scope_id().with(("hm_r", &row.id)), Sense::click());
            let bg = if rresp.hovered() {
                palette.accent_soft.gamma_multiply(0.55)
            } else if row.has_children {
                palette.panel_bg
            } else {
                palette.elevated_bg
            };
            painter.rect_filled(rrect, 0.0, bg);
            painter.rect_stroke(
                rrect,
                0.0,
                Stroke::new(0.5, palette.border_hairline),
                egui::StrokeKind::Inside,
            );
            let indent = (row.depth as f32) * 12.0;
            let arrow = if row.has_children {
                if row.is_expanded {
                    "▾ "
                } else {
                    "▸ "
                }
            } else {
                "  "
            };
            let label_txt = if row.has_children && !row.is_expanded {
                format!("{arrow}{} ({})", row.label, row.child_count)
            } else {
                format!("{arrow}{}", row.label)
            };
            painter.text(
                Pos2::new(rrect.left() + 6.0 + indent, rrect.center().y),
                Align2::LEFT_CENTER,
                label_txt,
                FontId::proportional(11.5),
                if row.has_children {
                    palette.text_primary
                } else {
                    palette.text_muted
                },
            );
            if rresp.clicked() {
                if row.has_children {
                    if row.is_expanded {
                        state.expanded_rows.remove(&row.id);
                    } else {
                        state.expanded_rows.insert(row.id.clone());
                    }
                } else {
                    action.selected = Some(row.id.clone());
                }
            }

            for (ci, cell) in model.cells[ri].iter().take(max_cols).enumerate() {
                let x = origin.x + row_hdr_w + ci as f32 * col_w;
                let crect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(col_w, cell_h));
                let fill = if cell.count > 0 && model.max_count > 0 {
                    let t = (cell.count as f32 / model.max_count as f32).clamp(0.18, 1.0);
                    palette.accent.gamma_multiply(0.18 + 0.65 * t)
                } else {
                    Color32::TRANSPARENT
                };
                painter.rect_filled(crect, 0.0, fill);
                painter.rect_stroke(
                    crect,
                    0.0,
                    Stroke::new(0.4, palette.border_hairline),
                    egui::StrokeKind::Inside,
                );
                if cell.count > 0 {
                    let txt_col = if cell.count * 2 >= model.max_count.max(1) && !palette.is_dark {
                        Color32::WHITE
                    } else {
                        palette.text_primary
                    };
                    painter.text(
                        crect.center(),
                        Align2::CENTER_CENTER,
                        cell.count.to_string(),
                        FontId::proportional(11.0),
                        txt_col,
                    );
                    let cresp = ui.interact(
                        crect,
                        ui.scope_id().with(("hm_cell", ri, ci)),
                        Sense::click(),
                    );
                    if cresp.clicked() {
                        action.selected = Some(row.id.clone());
                    }
                    cresp.on_hover_text(cell.samples.join("\n"));
                }
            }

            let tx = origin.x + row_hdr_w + max_cols as f32 * col_w + 8.0;
            let rt = model.row_totals[ri];
            if rt > 0 {
                let bw = ((rt as f32 / max_rt) * 28.0).max(3.0);
                painter.rect_filled(
                    Rect::from_min_size(Pos2::new(tx, y + 8.0), Vec2::new(bw, 10.0)),
                    2.0,
                    palette.text_muted.gamma_multiply(0.65),
                );
                painter.text(
                    Pos2::new(tx + bw + 4.0, y + cell_h * 0.5),
                    Align2::LEFT_CENTER,
                    rt.to_string(),
                    FontId::proportional(10.0),
                    palette.text_muted,
                );
            }
        }

        let max_ct = model.col_totals.iter().copied().max().unwrap_or(1).max(1);
        let by = origin.y + col_hdr_h + max_rows as f32 * cell_h + 4.0;
        for (ci, &ct) in model.col_totals.iter().take(max_cols).enumerate() {
            if ct == 0 {
                continue;
            }
            let x = origin.x + row_hdr_w + ci as f32 * col_w + col_w * 0.5;
            let bh = ((ct as f32 / max_ct as f32) * 18.0).max(3.0);
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(x - 3.0, by), Vec2::new(6.0, bh)),
                1.5,
                palette.text_muted.gamma_multiply(0.7),
            );
            painter.text(
                Pos2::new(x, by + bh + 7.0),
                Align2::CENTER_CENTER,
                ct.to_string(),
                FontId::proportional(9.5),
                palette.text_muted,
            );
        }
    });

    action
}
