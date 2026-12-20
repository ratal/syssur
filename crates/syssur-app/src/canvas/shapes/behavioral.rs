use super::*;

impl DiagramCanvas {
    pub(super) fn paint_action_box(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            origin,
            lod,
            selected,
            is_container,
            paint_ports,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let is_def = meta.is_some_and(|m| m.is_def);
        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((14.0 * self.zoom).clamp(4.0, 18.0) as u8)
        };
        let bs = ShapePalette::from_theme(palette).action;
        let fill = if is_container {
            bs.container_fill
        } else {
            bs.fill
        };
        let border = if selected { sel_stroke } else { bs.border };
        let (stereo_col, text_col, div_col, meta_col) =
            (bs.stereo, bs.title, bs.divider, bs.meta_text);
        let is_abs = is_abstract_meta(meta);
        let border_stroke = Stroke::new(if selected { 2.2 } else { 1.4 }, border);
        let stereo = meta
            .map(|m| m.stereotype.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(if is_def {
                "«action def»"
            } else {
                "«action»"
            });
        let label_lower = node.label.trim_start().to_ascii_lowercase();
        let trigger_body = label_lower.strip_prefix("accept ").unwrap_or(&label_lower);
        let is_send = !is_container && stereo.contains("send");
        let is_accept_raw = !is_container && stereo.contains("accept");
        let is_time_trigger = is_accept_raw
            && (trigger_body.starts_with("after ") || trigger_body.starts_with("at "));
        let is_accept_signal = is_accept_raw && !is_time_trigger;
        let notch = (16.0 * self.zoom)
            .min(rect.width() * 0.18)
            .min(rect.height() * 0.35);

        if is_send {
            // Table 15: Send signal action — convex-right pentagon.
            let pts = vec![
                rect.left_top(),
                Pos2::new(rect.right() - notch, rect.top()),
                Pos2::new(rect.right(), rect.center().y),
                Pos2::new(rect.right() - notch, rect.bottom()),
                rect.left_bottom(),
            ];
            painter.add(egui::Shape::convex_polygon(pts, fill, border_stroke));
        } else if is_accept_signal {
            // Table 15: Accept signal action — concave-left pentagon (filled via 2 convex parts + closed stroke).
            let pts = vec![
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
                Pos2::new(rect.left() + notch, rect.center().y),
            ];
            painter.add(egui::Shape::Path(egui::epaint::PathShape::convex_polygon(
                vec![
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    Pos2::new(rect.left() + notch, rect.center().y),
                ],
                fill,
                Stroke::NONE,
            )));
            painter.add(egui::Shape::Path(egui::epaint::PathShape::convex_polygon(
                vec![
                    rect.left_bottom(),
                    rect.right_bottom(),
                    Pos2::new(rect.left() + notch, rect.center().y),
                ],
                fill,
                Stroke::NONE,
            )));
            painter.add(egui::Shape::closed_line(pts, border_stroke));
        } else {
            painter.rect_filled(rect, radius, fill);
            if is_variation_meta(meta) {
                paint_dashed_rect(painter, rect, border_stroke);
            } else {
                painter.rect_stroke(rect, radius, border_stroke, StrokeKind::Inside);
            }
            if is_time_trigger && lod != RenderLod::Macro {
                let half = (6.0 * self.zoom).clamp(4.0, 9.0);
                let cx = rect.left() + 14.0 * self.zoom;
                let cy = rect.center().y;
                let hg_stroke = Stroke::new(1.3, stereo_col);
                painter.line_segment(
                    [
                        Pos2::new(cx - half, cy - half),
                        Pos2::new(cx + half, cy - half),
                    ],
                    hg_stroke,
                );
                painter.line_segment(
                    [
                        Pos2::new(cx + half, cy - half),
                        Pos2::new(cx - half, cy + half),
                    ],
                    hg_stroke,
                );
                painter.line_segment(
                    [
                        Pos2::new(cx - half, cy + half),
                        Pos2::new(cx + half, cy + half),
                    ],
                    hg_stroke,
                );
                painter.line_segment(
                    [
                        Pos2::new(cx + half, cy + half),
                        Pos2::new(cx - half, cy - half),
                    ],
                    hg_stroke,
                );
            }
        }
        if lod != RenderLod::Macro {
            let type_suffix = meta
                .and_then(|m| m.type_name.as_deref())
                .map(|tn| format!(" : {tn}"))
                .unwrap_or_default();
            if is_container {
                paint_styled_text(
                    painter,
                    rect.left_top() + Vec2::new(10.0 * self.zoom, 7.0 * self.zoom),
                    Align2::LEFT_TOP,
                    &format!("{stereo} {}{type_suffix}", node.label),
                    FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                    text_col,
                    is_abs,
                );
            } else {
                let text_cx = if is_accept_signal {
                    rect.left() + (rect.width() + notch * 0.5) * 0.5
                } else if is_send {
                    rect.left() + (rect.width() - notch * 0.5) * 0.5
                } else if is_time_trigger {
                    rect.left() + (rect.width() + 16.0 * self.zoom) * 0.5
                } else {
                    rect.center().x
                };
                painter.text(
                    Pos2::new(text_cx, rect.top() + 5.0 * self.zoom),
                    Align2::CENTER_TOP,
                    stereo,
                    FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                    stereo_col,
                );
                paint_styled_text(
                    painter,
                    Pos2::new(text_cx, rect.top() + 19.0 * self.zoom),
                    Align2::CENTER_TOP,
                    &format!("{}{type_suffix}", node.label),
                    FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                    text_col,
                    is_abs,
                );
                if lod == RenderLod::Micro {
                    if let Some(attrs) = meta
                        .map(|m| m.attributes.as_slice())
                        .filter(|a| !a.is_empty())
                    {
                        self.paint_meta_compartment(ctx, 39.0, div_col, meta_col, attrs);
                    }
                }
            }
        }
        if lod == RenderLod::Micro && paint_ports {
            let nkey = node.path.canonical_key();
            for port in &node.ports {
                self.paint_port(painter, &nkey, port, origin, palette);
            }
        }
    }

    pub(super) fn paint_state_box(&self, ctx: &NodePaintCtx<'_>) {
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
        let is_def = meta.is_some_and(|m| m.is_def);
        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((14.0 * self.zoom).clamp(5.0, 18.0) as u8)
        };
        let bs = ShapePalette::from_theme(palette).state;
        let fill = if is_container {
            bs.container_fill
        } else {
            bs.fill
        };
        let border = if selected { sel_stroke } else { bs.border };
        let (stereo_col, text_col, div_col, meta_col) =
            (bs.stereo, bs.title, bs.divider, bs.meta_text);
        let is_abs = is_abstract_meta(meta);
        let border_stroke = Stroke::new(if selected { 2.2 } else { 1.5 }, border);
        painter.rect_filled(rect, radius, fill);
        if is_variation_meta(meta) {
            paint_dashed_rect(painter, rect, border_stroke);
        } else {
            painter.rect_stroke(rect, radius, border_stroke, StrokeKind::Inside);
        }
        if lod != RenderLod::Macro {
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(if is_def { "«state def»" } else { "«state»" });
            painter.text(
                Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
                Align2::CENTER_TOP,
                stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                stereo_col,
            );
            paint_styled_text(
                painter,
                Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                Align2::CENTER_TOP,
                &node.label,
                FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                text_col,
                is_abs,
            );
            if stereo.contains("parallel") && is_container {
                let sep_y = rect.top() + rect.height() * 0.55;
                paint_dashed_line(
                    painter,
                    Pos2::new(rect.left() + 6.0 * self.zoom, sep_y),
                    Pos2::new(rect.right() - 6.0 * self.zoom, sep_y),
                    Stroke::new(1.1, div_col),
                );
            }
            if lod == RenderLod::Micro {
                if let Some(attrs) = meta
                    .map(|m| m.attributes.as_slice())
                    .filter(|a| !a.is_empty())
                {
                    self.paint_meta_compartment(ctx, 39.0, div_col, meta_col, attrs);
                }
            }
        }
    }

    pub(super) fn paint_requirement_card(&self, ctx: &NodePaintCtx<'_>) {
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
            CornerRadius::same((10.0 * self.zoom).clamp(4.0, 13.0) as u8)
        };
        let rc = ShapePalette::from_theme(palette).requirement;
        let (fill, accent, default_stereo) = if node.shape == NodeShape::ConstraintCard {
            (
                rc.constraint_fill,
                rc.constraint_accent,
                if is_def {
                    "«constraint def»"
                } else {
                    "«constraint»"
                },
            )
        } else {
            (
                rc.req_fill,
                rc.req_accent,
                if is_def {
                    "«requirement def»"
                } else {
                    "«requirement»"
                },
            )
        };
        let (title_col, attr_col, doc_col, div_col) = (rc.title, rc.attr, rc.doc, rc.divider);
        let stereo = meta
            .map(|m| m.stereotype.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default_stereo);
        let is_abs = is_abstract_meta(meta);
        let req_stroke = Stroke::new(
            if selected { 2.2 } else { 1.4 },
            if selected { sel_stroke } else { accent },
        );
        painter.rect_filled(rect, radius, fill);
        if is_variation_meta(meta) {
            paint_dashed_rect(painter, rect, req_stroke);
        } else {
            painter.rect_stroke(rect, radius, req_stroke, StrokeKind::Inside);
        }
        let id_badge = meta
            .and_then(|m| m.short_id.as_deref())
            .map(|id| format!("<{id}> "))
            .unwrap_or_default();
        let type_suffix = meta
            .and_then(|m| m.type_name.as_deref())
            .map(|tn| format!(" : {tn}"))
            .unwrap_or_default();
        painter.text(
            Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
            Align2::CENTER_TOP,
            stereo,
            FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
            accent,
        );
        paint_styled_text(
            painter,
            Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
            Align2::CENTER_TOP,
            &format!("{id_badge}{}{type_suffix}", node.label),
            FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
            title_col,
            is_abs,
        );
        if lod == RenderLod::Micro {
            let attrs = meta.map(|m| m.attributes.as_slice()).unwrap_or(&[]);
            let doc = meta.and_then(|m| m.doc.as_deref());
            if !attrs.is_empty() || doc.is_some() {
                let div_y = rect.top() + 37.0 * self.zoom;
                painter.line_segment(
                    [
                        Pos2::new(rect.left(), div_y),
                        Pos2::new(rect.right(), div_y),
                    ],
                    Stroke::new(1.0, div_col),
                );
                let mut y_off = 41.0 * self.zoom;
                let attr_font = FontId::monospace((10.5 * self.zoom).clamp(8.0, 13.5));
                for attr in attrs {
                    painter.text(
                        rect.left_top() + Vec2::new(8.0 * self.zoom, y_off),
                        Align2::LEFT_TOP,
                        attr,
                        attr_font.clone(),
                        attr_col,
                    );
                    y_off += 14.5 * self.zoom;
                }
                if let Some(doc_text) = doc {
                    if !attrs.is_empty() {
                        y_off += 2.0 * self.zoom;
                        let sep_y = rect.top() + y_off;
                        painter.line_segment(
                            [
                                Pos2::new(rect.left(), sep_y),
                                Pos2::new(rect.right(), sep_y),
                            ],
                            Stroke::new(0.8, div_col),
                        );
                        y_off += 4.0 * self.zoom;
                    }
                    let font_id = FontId::proportional((11.0 * self.zoom).clamp(8.5, 14.0));
                    let wrap_w = (rect.width() - 16.0 * self.zoom).max(40.0);
                    let galley = painter.layout(doc_text.to_string(), font_id, doc_col, wrap_w);
                    painter.galley(
                        rect.left_top() + Vec2::new(8.0 * self.zoom, y_off),
                        galley,
                        doc_col,
                    );
                }
            }
        }
        self.paint_node_badges(painter, meta, rect, lod, palette);
    }

    pub(super) fn paint_lifeline(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            origin,
            lod,
            selected,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let header_h = (44.0 * self.zoom).min(rect.height());
        let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
        let radius = CornerRadius::same((8.0 * self.zoom).clamp(3.0, 12.0) as u8);
        let lc = ShapePalette::from_theme(palette).lifeline;
        let (fill, default_border, stem_col, stereo_col, title_col) =
            (lc.fill, lc.border, lc.stem, lc.stereo, lc.title);
        let border_col = if selected { sel_stroke } else { default_border };
        painter.rect_filled(header_rect, radius, fill);
        painter.rect_stroke(
            header_rect,
            radius,
            Stroke::new(if selected { 2.2 } else { 1.4 }, border_col),
            StrokeKind::Inside,
        );

        let cx = rect.center().x;
        if rect.bottom() > header_rect.bottom() + 2.0 {
            paint_dashed_line(
                painter,
                Pos2::new(cx, header_rect.bottom()),
                Pos2::new(cx, rect.bottom()),
                Stroke::new(1.3, stem_col),
            );
        }

        if lod != RenderLod::Macro {
            let text_painter = if header_rect.width() > 6.0 && header_rect.height() > 6.0 {
                painter.with_clip_rect(header_rect.shrink(2.0))
            } else {
                painter.clone()
            };
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«part»");
            text_painter.text(
                Pos2::new(cx, header_rect.top() + 5.0 * self.zoom),
                Align2::CENTER_TOP,
                stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                stereo_col,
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
                Pos2::new(cx, header_rect.top() + 19.0 * self.zoom),
                Align2::CENTER_TOP,
                &title,
                FontId::proportional((13.0 * self.zoom).clamp(9.5, 17.5)),
                title_col,
                is_abstract_meta(meta),
            );
        }

        if lod == RenderLod::Micro {
            let dot_r = (3.5 * self.zoom).clamp(2.4, 5.0);
            for port in &node.ports {
                let p = self.world_to_screen(Pos2::new(port.anchor.x, port.anchor.y), origin);
                painter.circle_filled(p, dot_r, palette.port_normal);
            }
        }
    }
}
