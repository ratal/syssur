use super::*;

impl DiagramCanvas {
    pub(super) fn paint_case_oval(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            lod,
            selected,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let is_def = meta.is_some_and(|m| m.is_def);
        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((11.0 * self.zoom).clamp(4.0, 14.0) as u8)
        };
        let cc = ShapePalette::from_theme(palette).case_oval;
        let (fill, default_border, text_col, muted_col, div_col) =
            (cc.fill, cc.border, cc.title, cc.muted, cc.divider);
        let border_col = if selected { sel_stroke } else { default_border };
        let case_stroke = Stroke::new(if selected { 2.2 } else { 1.4 }, border_col);
        painter.rect_filled(rect, radius, fill);
        if is_variation_meta(meta) {
            paint_dashed_rect(painter, rect, case_stroke);
        } else {
            painter.rect_stroke(rect, radius, case_stroke, StrokeKind::Inside);
        }
        if lod != RenderLod::Macro {
            let text_painter = if rect.width() > 6.0 && rect.height() > 6.0 {
                painter.with_clip_rect(rect.shrink(3.0))
            } else {
                painter.clone()
            };
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«case»");
            text_painter.text(
                rect.center_top() + Vec2::new(0.0, 5.0 * self.zoom),
                Align2::CENTER_TOP,
                stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 12.5)),
                default_border,
            );
            let title = match (
                meta.and_then(|m| m.type_name.as_deref()),
                meta.and_then(|m| m.specializes.as_deref()),
            ) {
                (Some(tn), _) => format!("{} : {tn}", node.label),
                (None, Some(sp)) => format!("{} :> {sp}", node.label),
                (None, None) => node.label.clone(),
            };
            paint_styled_text(
                &text_painter,
                Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                Align2::CENTER_TOP,
                &title,
                FontId::proportional((13.0 * self.zoom).clamp(9.5, 17.0)),
                text_col,
                is_abstract_meta(meta),
            );
            if lod == RenderLod::Micro {
                if let Some(doc_text) = meta.and_then(|m| m.doc.as_deref()) {
                    let div_y = (rect.top() + 37.0 * self.zoom).min(rect.bottom() - 4.0);
                    painter.line_segment(
                        [
                            Pos2::new(rect.left(), div_y),
                            Pos2::new(rect.right(), div_y),
                        ],
                        Stroke::new(1.0, div_col),
                    );
                    text_painter.text(
                        Pos2::new(rect.center().x, div_y + 3.0 * self.zoom),
                        Align2::CENTER_TOP,
                        "objective",
                        FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                        muted_col,
                    );
                    let wrap_w = (rect.width() - 16.0 * self.zoom).max(40.0);
                    let galley = text_painter.layout(
                        doc_text.to_string(),
                        FontId::proportional((11.0 * self.zoom).clamp(8.5, 14.0)),
                        muted_col,
                        wrap_w,
                    );
                    text_painter.galley(
                        Pos2::new(rect.left() + 8.0 * self.zoom, div_y + 18.0 * self.zoom),
                        galley,
                        muted_col,
                    );
                }
            }
        }
    }

    pub(super) fn paint_actor_stick_figure(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            lod,
            selected,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let default_col = ShapePalette::from_theme(palette).actor_stroke;
        let col = if selected { sel_stroke } else { default_col };
        if selected {
            painter.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.4, sel_stroke),
                StrokeKind::Inside,
            );
        }
        let fig_h = (rect.height() - 22.0 * self.zoom).clamp(18.0, 52.0);
        let cx = rect.center().x;
        let top_y = rect.top() + 4.0 * self.zoom;
        let head_r = (fig_h * 0.17).clamp(3.0, 8.0);
        let head_c = Pos2::new(cx, top_y + head_r);
        let neck_y = head_c.y + head_r;
        let shoulder_y = neck_y + fig_h * 0.14;
        let hip_y = neck_y + fig_h * 0.48;
        let foot_y = top_y + fig_h;
        let arm_span = head_r * 1.9;
        let leg_span = head_r * 1.5;
        let stroke = Stroke::new(if selected { 2.2 } else { 1.6 }, col);

        painter.circle_stroke(head_c, head_r, stroke);
        painter.line_segment([Pos2::new(cx, neck_y), Pos2::new(cx, hip_y)], stroke);
        painter.line_segment(
            [
                Pos2::new(cx - arm_span, shoulder_y),
                Pos2::new(cx + arm_span, shoulder_y),
            ],
            stroke,
        );
        painter.line_segment(
            [Pos2::new(cx, hip_y), Pos2::new(cx - leg_span, foot_y)],
            stroke,
        );
        painter.line_segment(
            [Pos2::new(cx, hip_y), Pos2::new(cx + leg_span, foot_y)],
            stroke,
        );

        if lod != RenderLod::Macro {
            let title = match (
                meta.and_then(|m| m.type_name.as_deref()),
                meta.and_then(|m| m.specializes.as_deref()),
            ) {
                (Some(tn), _) => format!("{} : {tn}", node.label),
                (None, Some(sp)) => format!("{} :> {sp}", node.label),
                (None, None) => node.label.clone(),
            };
            paint_styled_text(
                painter,
                Pos2::new(cx, foot_y + 4.0 * self.zoom),
                Align2::CENTER_TOP,
                &title,
                FontId::proportional((12.0 * self.zoom).clamp(9.0, 16.0)),
                palette.text_primary,
                is_abstract_meta(meta),
            );
        }
    }

    pub(super) fn paint_comment_note(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            lod,
            selected,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let fold = (12.0 * self.zoom)
            .clamp(6.0, 18.0)
            .min(rect.width() * 0.25)
            .min(rect.height() * 0.35);
        let cc = ShapePalette::from_theme(palette).comment;
        let (fill, ear_fill, accent, title_col, attr_col, body_col) =
            (cc.fill, cc.ear_fill, cc.accent, cc.title, cc.attr, cc.body);
        let border_col = if selected { sel_stroke } else { accent };
        let stroke = Stroke::new(if selected { 2.2 } else { 1.3 }, border_col);

        let tl = rect.left_top();
        let tr_fold_top = Pos2::new(rect.right() - fold, rect.top());
        let tr_fold_side = Pos2::new(rect.right(), rect.top() + fold);
        let br = rect.right_bottom();
        let bl = rect.left_bottom();
        let fold_corner = Pos2::new(rect.right() - fold, rect.top() + fold);

        painter.add(egui::Shape::convex_polygon(
            vec![tl, tr_fold_top, tr_fold_side, br, bl],
            fill,
            stroke,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![tr_fold_top, tr_fold_side, fold_corner],
            ear_fill,
            Stroke::new(1.0, border_col),
        ));

        if lod == RenderLod::Macro {
            return;
        }
        let text_painter = if rect.width() > 6.0 && rect.height() > 6.0 {
            painter.with_clip_rect(rect.shrink(3.0))
        } else {
            painter.clone()
        };

        let mut y = rect.top() + 5.0 * self.zoom;
        let header_cx = (rect.left() + (rect.right() - fold)) * 0.5;
        let stereo = meta.map(|m| m.stereotype.as_str()).unwrap_or("");
        if !stereo.is_empty() {
            text_painter.text(
                Pos2::new(header_cx, y),
                Align2::CENTER_TOP,
                stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                accent,
            );
            y += 14.0 * self.zoom;
        }
        if !node.label.is_empty() {
            text_painter.text(
                Pos2::new(header_cx, y),
                Align2::CENTER_TOP,
                &node.label,
                FontId::proportional((12.0 * self.zoom).clamp(9.0, 16.0)),
                title_col,
            );
            y += 15.0 * self.zoom;
        }

        let x_left = rect.left() + 8.0 * self.zoom;
        if let Some(m) = meta {
            for attr in &m.attributes {
                text_painter.text(
                    Pos2::new(x_left, y),
                    Align2::LEFT_TOP,
                    attr,
                    FontId::monospace((10.5 * self.zoom).clamp(8.0, 13.5)),
                    attr_col,
                );
                y += 14.5 * self.zoom;
            }
            if let Some(ref body) = m.doc {
                let wrap_w = (rect.width()
                    - 16.0 * self.zoom
                    - if y < rect.top() + fold { fold } else { 0.0 })
                .max(40.0);
                let galley = text_painter.layout(
                    body.clone(),
                    FontId::proportional((11.5 * self.zoom).clamp(8.5, 14.5)),
                    body_col,
                    wrap_w,
                );
                text_painter.galley(Pos2::new(x_left, y), galley, body_col);
            }
        }
    }

    pub(super) fn paint_package_folder(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            lod,
            selected,
            is_container,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let attrs = meta.map(|m| m.attributes.as_slice()).unwrap_or(&[]);
        let pkg_stereo = meta.map(|m| m.stereotype.as_str()).unwrap_or("«package»");
        let is_lib = pkg_stereo.contains("library");
        let is_imported = meta.is_some_and(|m| m.stereotype.contains("import"));

        let tab_h = (PACKAGE_TAB_H * self.zoom).min(rect.height() * 0.35);
        let desired_tab_w = (node.label.chars().count() as f32 * 7.8 + 20.0) * self.zoom;
        let min_tab_w = (rect.width() * 0.32).min(rect.width());
        let max_tab_w = (rect.width() * 0.88).max(min_tab_w);
        let tab_w =
            desired_tab_w.clamp(min_tab_w.max(36.0 * self.zoom).min(rect.width()), max_tab_w);

        let tab_rect = Rect::from_min_max(
            rect.left_top(),
            Pos2::new((rect.left() + tab_w).min(rect.right()), rect.top() + tab_h),
        );
        let body_rect = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + tab_h),
            rect.right_bottom(),
        );

        let sp = ShapePalette::from_theme(palette);
        let border_col = if selected {
            sel_stroke
        } else {
            sp.package_border(pkg_stereo, is_lib)
        };
        let stroke = Stroke::new(if selected { 2.2 } else { 1.3 }, border_col);
        let pk = sp.package;
        let body_fill = if is_container {
            pk.container_fill
        } else if is_lib {
            pk.lib_fill
        } else {
            pk.body_fill
        };
        let tab_fill = if is_lib { pk.lib_tab_fill } else { pk.tab_fill };
        let member_col = pk.member_text;

        painter.rect_filled(tab_rect, CornerRadius::ZERO, tab_fill);
        painter.rect_filled(body_rect, CornerRadius::ZERO, body_fill);
        if is_imported {
            for r in [tab_rect, body_rect] {
                paint_dashed_line(painter, r.left_top(), r.right_top(), stroke);
                paint_dashed_line(painter, r.right_top(), r.right_bottom(), stroke);
                paint_dashed_line(painter, r.right_bottom(), r.left_bottom(), stroke);
                paint_dashed_line(painter, r.left_bottom(), r.left_top(), stroke);
            }
        } else {
            painter.rect_stroke(tab_rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_stroke(body_rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        }

        if lod == RenderLod::Macro {
            return;
        }
        let text_color = palette.text_primary;
        let tab_clip = if tab_rect.width() > 6.0 && tab_rect.height() > 6.0 {
            painter.with_clip_rect(tab_rect.shrink(2.0))
        } else {
            painter.clone()
        };
        tab_clip.text(
            tab_rect.center(),
            Align2::CENTER_CENTER,
            &node.label,
            FontId::proportional((12.5 * self.zoom).clamp(9.0, 17.0)),
            text_color,
        );
        if is_lib {
            let lib_clip = painter.with_clip_rect(body_rect.shrink(2.0));
            lib_clip.text(
                Pos2::new(body_rect.center().x, body_rect.top() + 4.0 * self.zoom),
                Align2::CENTER_TOP,
                pkg_stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 12.5)),
                border_col,
            );
        }
        if !is_container && lod == RenderLod::Micro && !attrs.is_empty() {
            let body_clip = painter.with_clip_rect(body_rect.shrink(3.0));
            let mut y = body_rect.top() + if is_lib { 20.0 } else { 5.0 } * self.zoom;
            body_clip.text(
                Pos2::new(body_rect.center().x, y),
                Align2::CENTER_TOP,
                "members",
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                palette.text_muted,
            );
            y += 16.0 * self.zoom;
            for m in attrs.iter().take(8) {
                body_clip.text(
                    Pos2::new(body_rect.left() + 8.0 * self.zoom, y),
                    Align2::LEFT_TOP,
                    m,
                    FontId::monospace((10.5 * self.zoom).clamp(8.0, 13.5)),
                    member_col,
                );
                y += 15.0 * self.zoom;
            }
        } else if !is_container && !is_lib {
            let body_clip = if body_rect.width() > 6.0 && body_rect.height() > 6.0 {
                painter.with_clip_rect(body_rect.shrink(3.0))
            } else {
                painter.clone()
            };
            body_clip.text(
                body_rect.center(),
                Align2::CENTER_CENTER,
                pkg_stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                palette.text_muted,
            );
        }
    }
}
